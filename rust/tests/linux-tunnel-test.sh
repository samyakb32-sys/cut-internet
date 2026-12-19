#!/usr/bin/env bash
# End-to-end test of the packet engine on Linux (needs root, iproute2, curl,
# dig, python3, setpriv). Set VIA_JNI=1 to run the engine's callbacks through a
# JVM and the app's JNI code (needs a JDK). BIG_MB sets the download size
# (default 5); RELEASE=1 tests an optimised build. Like Android's per-app VPN, only uid 1000 is routed
# into the tunnel; the engine itself (root) reaches the network directly.
set -u
cd "$(dirname "$0")/.."
PROFILE=debug; CARGO_FLAGS=""
[ "${RELEASE:-}" = 1 ] && { PROFILE=release; CARGO_FLAGS=--release; }
if [ "${VIA_JNI:-}" = 1 ]; then
  JH=$(dirname "$(dirname "$(readlink -f "$(which javac)")")")
  export LD_LIBRARY_PATH="$JH/lib/server:${LD_LIBRARY_PATH:-}"
  CP=$(mktemp -d) && javac -d "$CP" tests/jni/com/cutinternet/Native.java || exit 1
  cargo build -q $CARGO_FLAGS --example jni_tunnel || exit 1
  ENGINE="./target/$PROFILE/examples/jni_tunnel ct0 $CP"
  AD_LOG="AD BLOCKED for uid 1000 (java)"
else
  cargo build -q $CARGO_FLAGS --example linux_tunnel || exit 1
  ENGINE="./target/$PROFILE/examples/linux_tunnel ct0"
  AD_LOG="AD BLOCKED for uid 1000"
fi

HOSTIP=$(ip -4 route get 1.1.1.1 | sed -n 's/.* src \([0-9.]*\).*/\1/p')
W=$(mktemp -d) && chmod 777 "$W"
cleanup() {
  kill $(jobs -p) 2>/dev/null
  ip rule del pref 5 2>/dev/null; ip rule add pref 0 lookup local 2>/dev/null; ip rule del pref 10 2>/dev/null
  sleep 0.5 # let the engine close the tunnel
  ip route flush table 100 2>/dev/null; ip tuntap del dev ct0 mode tun 2>/dev/null
  rm -rf "$W"
}
trap cleanup EXIT

ip tuntap add dev ct0 mode tun
ip addr add 10.111.222.1/32 dev ct0
export MTU=${MTU:-9000} # same as the app
ip link set ct0 up mtu $MTU
# The test servers live on this host, so let replies "from" its own address in.
sysctl -qw net.ipv4.conf.ct0.accept_local=1 net.ipv4.conf.ct0.rp_filter=0 net.ipv4.conf.all.rp_filter=0
# uid 1000 -> tunnel, even for this host's own addresses
ip rule add pref 10 lookup local && ip rule del pref 0
ip rule add pref 5 uidrange 1000-1000 lookup 100
ip route add default dev ct0 table 100

# A web server, a UDP echo server and a fake upstream DNS server.
head -c $(( ${BIG_MB:-5} * 1000000 )) /dev/urandom > "$W/big.bin"
(cd "$W" && exec python3 -m http.server 8000 --bind 0.0.0.0 >/dev/null 2>&1) &
python3 - "$HOSTIP" >/dev/null 2>&1 <<'PY' &
import socket, sys, threading
def echo():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("0.0.0.0", 9999))
    while True:
        d, a = s.recvfrom(2048); s.sendto(b"echo:" + d, a)
threading.Thread(target=echo, daemon=True).start()
ip = bytes(int(x) for x in sys.argv[1].split("."))
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("127.0.0.1", 53))
while True:
    q, a = s.recvfrom(2048)
    end = 12
    while q[end]: end += q[end] + 1
    end += 5
    r = q[:2] + b"\x81\x80" + q[4:6] + b"\x00\x01\x00\x00\x00\x00" + q[12:end]
    r += b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x3c\x00\x04" + ip
    s.sendto(r, a)
PY
TEST_DNS=127.0.0.1 $ENGINE 2> "$W/engine.log" &
EPID=$!
cpu_ms() { awk -v hz="$(getconf CLK_TCK)" '{print int(($14 + $15) * 1000 / hz)}' "/proc/$EPID/stat"; }
sleep 1.5

APP="setpriv --reuid=1000 --regid=1000 --clear-groups"
fail=0
check() { if [ "$2" = "$3" ]; then echo "PASS  $1"; else echo "FAIL  $1: got '$2', want '$3'"; fail=1; fi; }

c0=$(cpu_ms)
$APP curl -s -m 60 -o "$W/got.bin" -w "  (%{size_download} bytes in %{time_total}s)\n" "http://$HOSTIP:8000/big.bin"
echo "  engine CPU for the download: $(( $(cpu_ms) - c0 )) ms"
out=$(sha256sum < "$W/got.bin" | cut -c1-16)
check "${BIG_MB:-5} MB download through the tunnel is intact" "$out" "$(sha256sum < "$W/big.bin" | cut -c1-16)"

start=$(date +%s%N)
$APP curl -s -m 10 "http://$HOSTIP:81/" >/dev/null; rc=$?
ms=$(( ($(date +%s%N) - start) / 1000000 ))
check "blocked port is refused" "$rc" "7"
check "refusal is instant (<1s)" "$([ $ms -lt 1000 ] && echo yes || echo "no, ${ms}ms")" "yes"

check "ad domain gets NXDOMAIN" "$($APP dig +short +tries=1 +time=2 @10.111.222.2 googleads.g.doubleclick.net >/dev/null; $APP dig +tries=1 +time=2 @10.111.222.2 googleads.g.doubleclick.net | grep -o 'status: [A-Z]*')" "status: NXDOMAIN"
check "ad was counted" "$(grep -c "$AD_LOG" "$W/engine.log")" "2"
check "normal domain is answered by real DNS" "$($APP dig +short +tries=1 +time=3 @10.111.222.2 example.com)" "$HOSTIP"

$APP curl -s -m 5 "http://10.111.222.2:853/" >/dev/null; rc=$?
check "Private DNS port on our DNS address is refused" "$rc" "7"

out=$($APP python3 -c "
import socket; s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.settimeout(3)
s.sendto(b'hi',('$HOSTIP',9999)); print(s.recvfrom(100)[0].decode())" 2>&1)
check "UDP is forwarded both ways" "$out" "echo:hi"

[ $fail = 0 ] && echo "ALL PASSED" || { echo "--- engine log ---"; tail -20 "$W/engine.log"; exit 1; }
