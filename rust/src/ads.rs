//! Ad and ad-tracking servers used by in-app ad networks. A name is an ad name
//! if it, or any domain above it, is in this list (so "a.b.doubleclick.net"
//! matches "doubleclick.net"). Small on purpose: it targets the ad networks that
//! apps embed, and stays light on memory.

const AD_DOMAINS: &[&str] = &[
    // Google
    "doubleclick.net", "googlesyndication.com", "googleadservices.com",
    "googletagservices.com", "2mdn.net", "admob.com", "adsense.com",
    "pagead2.googlesyndication.com", "googleads.g.doubleclick.net",
    "imasdk.googleapis.com",
    // Meta
    "an.facebook.com", "ads.facebook.com",
    // AppLovin / MAX
    "applovin.com", "applvn.com", "applovin.net",
    // Unity Ads
    "unityads.unity3d.com", "ads.unity3d.com", "auction.unityads.unity3d.com",
    "config.unityads.unity3d.com", "unityads.unity.cn",
    // ironSource / LevelPlay
    "ironsrc.com", "ironsrc.mobi", "supersonicads.com", "is.com",
    // Mintegral
    "mintegral.com", "mintegral.net", "rayjump.com", "mtgglobals.com",
    // Pangle (TikTok ads)
    "pangle.io", "pangleglobal.com", "pangolin-sdk-toutiao.com",
    "pangolin-sdk-toutiao-b.com",
    // Vungle / Liftoff, Chartboost, AdColony / Digital Turbine, Fyber
    "vungle.com", "vungle.akadns.net", "liftoff.io", "chartboost.com",
    "adcolony.com", "fyber.com", "inner-active.mobi", "inneractive.mobi",
    // InMobi, Start.io, Appnext, Tapjoy, Yandex, Smaato, Ogury, Moloco
    "inmobi.com", "inmobicdn.net", "startappservice.com", "startapp.com",
    "appnext.com", "appnext.hs.llnwd.net", "tapjoy.com", "tapjoyads.com",
    "an.yandex.ru", "adfox.ru", "yandexadexchange.net", "mobile.yandexadexchange.net",
    "smaato.net", "smaato.com", "ogury.io", "presage.io", "moloco.com",
    "bidmachine.io", "verve.com", "pubnative.net", "adtiming.com",
    // Amazon, Criteo, programmatic exchanges
    "amazon-adsystem.com", "aax.amazon-adsystem.com", "criteo.com", "criteo.net",
    "adnxs.com", "rubiconproject.com", "pubmatic.com", "openx.net",
    "adsrvr.org", "casalemedia.com", "smartadserver.com", "adform.net",
    "33across.com", "sharethrough.com", "teads.tv", "taboola.com", "outbrain.com",
    "moatads.com", "adsafeprotected.com", "doubleverify.com", "serving-sys.com",
    "flashtalking.com", "media.net", "zedo.com", "revcontent.com", "mgid.com",
    "propellerads.com", "popads.net", "popcash.net", "adcash.com", "exoclick.com",
    "adsterra.com", "hilltopads.net", "admitad.com",
];

pub struct AdList {
    set: std::collections::HashSet<&'static str>,
}

impl AdList {
    pub fn new() -> Self {
        AdList { set: AD_DOMAINS.iter().copied().collect() }
    }

    /// True if `name` or a domain above it is an ad domain.
    pub fn is_ad(&self, name: &str) -> bool {
        let mut n = name.trim_end_matches('.');
        loop {
            if self.set.contains(n) { return true; }
            match n.find('.') {
                Some(i) => n = &n[i + 1..],
                None => return false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn matches_subdomains_only() {
        let l = super::AdList::new();
        assert!(l.is_ad("googleads.g.doubleclick.net"));
        assert!(l.is_ad("doubleclick.net"));
        assert!(l.is_ad("x.y.applovin.com."));
        assert!(!l.is_ad("notdoubleclick.net"));
        assert!(!l.is_ad("youtube.com"));
        assert!(!l.is_ad("com"));
    }
}
