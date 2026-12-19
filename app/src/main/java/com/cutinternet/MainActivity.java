package com.cutinternet;

import android.app.Activity;
import android.app.AlertDialog;
import android.app.TimePickerDialog;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.graphics.drawable.Drawable;
import android.net.VpnService;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputType;
import android.text.TextWatcher;
import android.text.format.DateFormat;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ListView;
import android.widget.TextView;
import android.widget.Toast;

import java.util.ArrayList;
import java.util.Calendar;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.Set;

public class MainActivity extends Activity {
    static final String EXTRA_STOP = "stop";
    private static final int REQ_VPN = 1;

    private static final class App {
        final String pkg;
        final String label;
        final int uid;
        App(String pkg, String label, int uid) { this.pkg = pkg; this.label = label; this.uid = uid; }
    }

    private final List<App> all = new ArrayList<>();
    private final List<App> shown = new ArrayList<>();
    /** Recently shown app icons; bounded so a long app list can't hog memory. */
    private final android.util.LruCache<String, Drawable> icons = new android.util.LruCache<>(80);
    private final Handler handler = new Handler(Looper.getMainLooper());
    private Set<String> blocked; // internet cut
    private Set<String> ads;     // only ads blocked
    private Button toggle, scheduleBtn, pinBtn;
    private TextView status;
    private View root;
    private Adapter adapter;
    private String filter = "";

    private boolean unlocked;
    private boolean pendingStop;
    private boolean inSystemDialog; // VPN consent screen: don't re-lock for it
    private Runnable afterVpnPermission;
    private AlertDialog pinDialog;

    private int shownStats = -1;
    private boolean shownRunning;

    /** Keeps the counts live, redrawing only when something changed. */
    private final Runnable ticker = new Runnable() {
        @Override public void run() {
            int v = Stats.version();
            boolean on = BlockVpnService.running;
            if (v != shownStats || on != shownRunning) {
                shownStats = v;
                shownRunning = on;
                adapter.notifyDataSetChanged();
                refresh();
            }
            handler.postDelayed(this, 2000);
        }
    };

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.activity_main);
        root = findViewById(R.id.root);
        toggle = findViewById(R.id.toggle);
        scheduleBtn = findViewById(R.id.schedule);
        pinBtn = findViewById(R.id.pin);
        status = findViewById(R.id.status);
        ListView list = findViewById(R.id.list);
        blocked = Prefs.blocked(this);
        ads = Prefs.ads(this);

        adapter = new Adapter();
        list.setAdapter(adapter);
        list.setOnItemClickListener((p, v, pos, id) -> chooseMode(shown.get(pos)));

        toggle.setOnClickListener(v -> {
            if (BlockVpnService.running) {
                Blocker.stop(this);
                refresh();
            } else {
                withVpnPermission(() -> Blocker.start(this, Prefs.MODE_MANUAL));
            }
        });
        findViewById(R.id.timer).setOnClickListener(v -> timerDialog());
        scheduleBtn.setOnClickListener(v -> scheduleDialog());
        pinBtn.setOnClickListener(v -> pinMenu());

        ((EditText) findViewById(R.id.search)).addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int a, int b, int c) { }
            public void onTextChanged(CharSequence s, int a, int b, int c) { }
            public void afterTextChanged(Editable s) {
                filter = s.toString().trim().toLowerCase(Locale.ROOT);
                applyFilter();
            }
        });

        pendingStop = getIntent().getBooleanExtra(EXTRA_STOP, false);
        loadApps();
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        if (intent.getBooleanExtra(EXTRA_STOP, false)) {
            pendingStop = true;
            if (unlocked) unlockedReady();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (PinLock.isSet(this) && !unlocked) {
            root.setVisibility(View.INVISIBLE);
            askPin();
        } else {
            unlocked = true;
            unlockedReady();
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        handler.removeCallbacks(ticker);
    }

    @Override
    protected void onStop() {
        super.onStop();
        if (!inSystemDialog) unlocked = false; // ask for the PIN again next time
    }

    private void unlockedReady() {
        root.setVisibility(View.VISIBLE);
        if (pendingStop) {
            pendingStop = false;
            getIntent().removeExtra(EXTRA_STOP); // don't stop again after a rotation
            Blocker.stop(this);
        }
        shownStats = -1; // redraw once now
        handler.removeCallbacks(ticker);
        handler.post(ticker);
    }

    // ------------------------------------------------------- per-app choice

    private static final int NORMAL = 0, ADS = 1, CUT = 2;

    private int modeOf(String pkg) {
        if (blocked.contains(pkg)) return CUT;
        if (ads.contains(pkg) && Prefs.adBlockSupported()) return ADS;
        return NORMAL;
    }

    private void chooseMode(App a) {
        String[] names;
        int[] modes;
        if (Prefs.adBlockSupported()) {
            names = new String[]{"Normal internet", "Block ads only", "Cut internet"};
            modes = new int[]{NORMAL, ADS, CUT};
        } else {
            names = new String[]{"Normal internet", "Cut internet"};
            modes = new int[]{NORMAL, CUT};
        }
        int current = modeOf(a.pkg), checked = 0;
        for (int i = 0; i < modes.length; i++) if (modes[i] == current) checked = i;
        new AlertDialog.Builder(this)
                .setTitle(a.label)
                .setSingleChoiceItems(names, checked, (d, which) -> {
                    setMode(a.pkg, modes[which]);
                    d.dismiss();
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    private void setMode(String pkg, int mode) {
        blocked.remove(pkg);
        ads.remove(pkg);
        if (mode == CUT) blocked.add(pkg);
        if (mode == ADS) ads.add(pkg);
        Prefs.setBlocked(this, blocked);
        Prefs.setAds(this, ads);
        adapter.notifyDataSetChanged();
        Blocker.refreshApps(this); // apply the change now
        refresh();
    }

    // ---------------------------------------------------------------- PIN

    private EditText pinField(String hint) {
        EditText e = new EditText(this);
        e.setInputType(InputType.TYPE_CLASS_NUMBER | InputType.TYPE_NUMBER_VARIATION_PASSWORD);
        e.setHint(hint);
        return e;
    }

    private View padded(View... views) {
        LinearLayout l = new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        int p = (int) (20 * getResources().getDisplayMetrics().density);
        l.setPadding(p, p / 2, p, 0);
        for (View v : views) l.addView(v);
        return l;
    }

    private void askPin() {
        if (pinDialog != null && pinDialog.isShowing()) return;
        EditText pin = pinField("PIN");
        pinDialog = new AlertDialog.Builder(this)
                .setTitle("Enter PIN")
                .setView(padded(pin))
                .setCancelable(false)
                .setPositiveButton("Unlock", (d, w) -> {
                    if (PinLock.check(this, pin.getText().toString())) {
                        unlocked = true;
                        unlockedReady();
                    } else {
                        Toast.makeText(this, "Wrong PIN", Toast.LENGTH_SHORT).show();
                        handler.post(this::askPin); // after this dialog has closed
                    }
                })
                .setNegativeButton("Exit", (d, w) -> finish())
                .create();
        pinDialog.show();
    }

    private void pinMenu() {
        if (!PinLock.isSet(this)) {
            setPinDialog();
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle("PIN lock is on")
                .setItems(new String[]{"Change PIN", "Remove PIN"}, (d, which) -> {
                    if (which == 0) {
                        setPinDialog();
                    } else {
                        PinLock.remove(this);
                        refresh();
                    }
                })
                .show();
    }

    private void setPinDialog() {
        EditText a = pinField("New PIN (at least 4 digits)");
        EditText b = pinField("Repeat PIN");
        new AlertDialog.Builder(this)
                .setTitle("Set PIN")
                .setMessage("The PIN will be needed to open this app and to stop blocking.")
                .setView(padded(a, b))
                .setPositiveButton("Save", (d, w) -> {
                    String p = a.getText().toString();
                    if (p.length() < 4) {
                        Toast.makeText(this, "Use at least 4 digits", Toast.LENGTH_SHORT).show();
                    } else if (!p.equals(b.getText().toString())) {
                        Toast.makeText(this, "PINs don't match", Toast.LENGTH_SHORT).show();
                    } else {
                        PinLock.set(this, p);
                        Toast.makeText(this, "PIN set", Toast.LENGTH_SHORT).show();
                        refresh();
                    }
                })
                .setNegativeButton("Cancel", null)
                .show();
    }

    // ------------------------------------------------------ timer + schedule

    private void timerDialog() {
        String[] names = {"15 minutes", "30 minutes", "1 hour", "2 hours", "4 hours", "8 hours"};
        int[] minutes = {15, 30, 60, 120, 240, 480};
        new AlertDialog.Builder(this)
                .setTitle("Block the chosen apps for…")
                .setItems(names, (d, which) -> withVpnPermission(() -> {
                    Prefs.setTimerEnd(this, System.currentTimeMillis() + minutes[which] * 60_000L);
                    if (!Blocker.start(this, Prefs.MODE_TIMER)) Prefs.setTimerEnd(this, 0);
                }))
                .show();
    }

    private void scheduleDialog() {
        if (!Prefs.scheduleOn(this)) {
            pickSchedule();
            return;
        }
        new AlertDialog.Builder(this)
                .setTitle("Daily schedule")
                .setMessage("Every day from " + scheduleText() + " the chosen apps are blocked.")
                .setPositiveButton("Change times", (d, w) -> pickSchedule())
                .setNegativeButton("Turn off", (d, w) -> {
                    Prefs.setSchedule(this, false, Prefs.scheduleStart(this), Prefs.scheduleEnd(this));
                    if (Prefs.MODE_SCHEDULE.equals(Prefs.mode(this))) Blocker.stop(this);
                    Scheduler.update(this);
                    refresh();
                })
                .setNeutralButton("Cancel", null)
                .show();
    }

    private void pickSchedule() {
        boolean h24 = DateFormat.is24HourFormat(this);
        int s0 = Prefs.scheduleStart(this), e0 = Prefs.scheduleEnd(this);
        TimePickerDialog start = new TimePickerDialog(this, (v, sh, sm) -> {
            TimePickerDialog end = new TimePickerDialog(this, (v2, eh, em) -> {
                int s = sh * 60 + sm, e = eh * 60 + em;
                if (s == e) {
                    Toast.makeText(this, "Start and stop can't be the same", Toast.LENGTH_SHORT).show();
                    return;
                }
                withVpnPermission(() -> {
                    Prefs.setSchedule(this, true, s, e);
                    if (Scheduler.inScheduleWindow(this) && !BlockVpnService.running) {
                        Blocker.start(this, Prefs.MODE_SCHEDULE);
                    } else if (Prefs.MODE_SCHEDULE.equals(Prefs.mode(this))
                            && !Scheduler.inScheduleWindow(this)) {
                        Blocker.stop(this);
                    }
                    Scheduler.update(this);
                    Toast.makeText(this, "Schedule: every day " + scheduleText(),
                            Toast.LENGTH_SHORT).show();
                });
            }, e0 / 60, e0 % 60, h24);
            end.setTitle("Give internet back at");
            end.show();
        }, s0 / 60, s0 % 60, h24);
        start.setTitle("Cut internet at");
        start.show();
    }

    private String time(int minutes) {
        Calendar c = Calendar.getInstance();
        c.set(Calendar.HOUR_OF_DAY, minutes / 60);
        c.set(Calendar.MINUTE, minutes % 60);
        return DateFormat.getTimeFormat(this).format(c.getTime());
    }

    private String scheduleText() {
        return time(Prefs.scheduleStart(this)) + " to " + time(Prefs.scheduleEnd(this));
    }

    // ----------------------------------------------------------- permissions

    /** Runs {@code then} once the VPN (and, if possible, notification) permission is in place. */
    private void withVpnPermission(Runnable then) {
        if (!Prefs.anyApps(this)) {
            Toast.makeText(this, "Choose at least one app first (tap it in the list)",
                    Toast.LENGTH_SHORT).show();
            return;
        }
        if (Build.VERSION.SDK_INT >= 33
                && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{android.Manifest.permission.POST_NOTIFICATIONS}, 2);
        }
        Runnable done = () -> { then.run(); refresh(); };
        Intent consent = VpnService.prepare(this);
        if (consent == null) {
            done.run();
        } else {
            afterVpnPermission = done;
            inSystemDialog = true;
            startActivityForResult(consent, REQ_VPN);
        }
    }

    @Override
    protected void onActivityResult(int req, int result, Intent data) {
        super.onActivityResult(req, result, data);
        if (req != REQ_VPN) return;
        inSystemDialog = false;
        Runnable r = afterVpnPermission;
        afterVpnPermission = null;
        if (result == RESULT_OK && r != null) r.run();
    }

    // ------------------------------------------------------------- app list

    private void loadApps() {
        status.setText("Loading apps…");
        new Thread(() -> {
            PackageManager pm = getPackageManager();
            List<App> apps = new ArrayList<>();
            for (ApplicationInfo ai : pm.getInstalledApplications(0)) {
                if (ai.packageName.equals(getPackageName())) continue;
                // Only apps that can use the internet.
                if (pm.checkPermission(android.Manifest.permission.INTERNET, ai.packageName)
                        != PackageManager.PERMISSION_GRANTED) continue;
                apps.add(new App(ai.packageName, ai.loadLabel(pm).toString(), ai.uid));
            }
            Collections.sort(apps, (a, b) -> a.label.compareToIgnoreCase(b.label));
            runOnUiThread(() -> {
                all.clear();
                all.addAll(apps);
                applyFilter();
                refresh();
            });
        }).start();
    }

    private void applyFilter() {
        shown.clear();
        for (App a : all) {
            if (filter.isEmpty()
                    || a.label.toLowerCase(Locale.ROOT).contains(filter)
                    || a.pkg.contains(filter)) {
                shown.add(a);
            }
        }
        adapter.notifyDataSetChanged();
    }

    private void refresh() {
        boolean on = BlockVpnService.running;
        toggle.setText(on ? "STOP BLOCKING" : "START BLOCKING");
        scheduleBtn.setText(Prefs.scheduleOn(this) ? "Schedule: on" : "Schedule");
        pinBtn.setText(PinLock.isSet(this) ? "PIN: on" : "PIN");
        if (all.isEmpty()) return;

        int nCut = blocked.size(), nAds = Prefs.adBlockSupported() ? ads.size() : 0;
        String text;
        if (on) {
            text = "ON: " + Notifier.summary(nCut, nAds);
            String until = Notifier.until(this);
            text += until != null ? " until " + until + "." : ".";
            int adsStopped = Stats.adsTotal();
            if (nAds > 0) text += "\nAds stopped so far: " + adsStopped + ".";
        } else if (nCut + nAds == 0) {
            text = "OFF: tap an app to cut its internet or block its ads.";
        } else {
            text = "OFF: press Start. (" + Notifier.summary(nCut, nAds) + ")";
        }
        if (Prefs.scheduleOn(this)) text += "\nSchedule: every day " + scheduleText() + ".";
        status.setText(text);
    }

    private class Adapter extends BaseAdapter {
        @Override public int getCount() { return shown.size(); }
        @Override public Object getItem(int i) { return shown.get(i); }
        @Override public long getItemId(int i) { return i; }

        @Override
        public View getView(int i, View v, ViewGroup parent) {
            if (v == null) v = getLayoutInflater().inflate(R.layout.row_app, parent, false);
            App a = shown.get(i);
            Drawable icon = icons.get(a.pkg);
            if (icon == null) {
                try { icon = getPackageManager().getApplicationIcon(a.pkg); }
                catch (PackageManager.NameNotFoundException e) { icon = null; }
                if (icon != null) icons.put(a.pkg, icon);
            }
            ((ImageView) v.findViewById(R.id.icon)).setImageDrawable(icon);
            ((TextView) v.findViewById(R.id.name)).setText(a.label);
            int mode = modeOf(a.pkg);
            TextView tag = v.findViewById(R.id.tag);
            TextView count = v.findViewById(R.id.count);
            String line = null;
            if (mode == CUT) {
                tag.setText("CUT");
                tag.setBackgroundColor(0xFFD32F2F);
                int n = Stats.tries(a.uid);
                if (n > 0) line = n + (n == 1 ? " try blocked" : " tries blocked");
                count.setTextColor(0xFFD32F2F);
            } else if (mode == ADS) {
                tag.setText("NO ADS");
                tag.setBackgroundColor(0xFF1565C0);
                int n = Stats.ads(a.uid);
                line = n + (n == 1 ? " ad stopped" : " ads stopped");
                count.setTextColor(0xFF1565C0);
            }
            tag.setVisibility(mode == NORMAL ? View.GONE : View.VISIBLE);
            count.setVisibility(line != null ? View.VISIBLE : View.GONE);
            count.setText(line);
            return v;
        }
    }
}
