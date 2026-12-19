package com.cutinternet;

import android.app.Activity;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.graphics.drawable.Drawable;
import android.net.VpnService;
import android.os.Bundle;
import android.text.Editable;
import android.text.TextWatcher;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.TextView;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

public class MainActivity extends Activity {
    private static final int REQ_VPN = 1;

    private static final class App {
        final String pkg;
        final String label;
        App(String pkg, String label) { this.pkg = pkg; this.label = label; }
    }

    private final List<App> all = new ArrayList<>();
    private final List<App> shown = new ArrayList<>();
    private final Map<String, Drawable> icons = new HashMap<>();
    private Set<String> blocked;
    private Button toggle;
    private TextView status;
    private Adapter adapter;
    private String filter = "";

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.activity_main);
        toggle = findViewById(R.id.toggle);
        status = findViewById(R.id.status);
        ListView list = findViewById(R.id.list);
        blocked = Prefs.blocked(this);

        adapter = new Adapter();
        list.setAdapter(adapter);
        list.setOnItemClickListener((p, v, pos, id) -> {
            String pkg = shown.get(pos).pkg;
            if (!blocked.remove(pkg)) blocked.add(pkg);
            Prefs.setBlocked(this, blocked);
            adapter.notifyDataSetChanged();
            if (BlockVpnService.running) startBlocking(); // apply the change now
            refresh();
        });

        toggle.setOnClickListener(v -> {
            if (BlockVpnService.running) {
                startService(new Intent(this, BlockVpnService.class)
                        .setAction(BlockVpnService.ACTION_STOP));
                BlockVpnService.running = false;
                refresh();
            } else {
                askPermissionThenStart();
            }
        });

        ((EditText) findViewById(R.id.search)).addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int a, int b, int c) { }
            public void onTextChanged(CharSequence s, int a, int b, int c) { }
            public void afterTextChanged(Editable s) {
                filter = s.toString().trim().toLowerCase(Locale.ROOT);
                applyFilter();
            }
        });

        loadApps();
    }

    @Override
    protected void onResume() {
        super.onResume();
        refresh();
    }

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
                apps.add(new App(ai.packageName, ai.loadLabel(pm).toString()));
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

    private void askPermissionThenStart() {
        if (blocked.isEmpty()) {
            status.setText("Tick at least one app first.");
            return;
        }
        Intent consent = VpnService.prepare(this);
        if (consent != null) {
            startActivityForResult(consent, REQ_VPN);
        } else {
            startBlocking();
        }
    }

    @Override
    protected void onActivityResult(int req, int result, Intent data) {
        super.onActivityResult(req, result, data);
        if (req == REQ_VPN && result == RESULT_OK) startBlocking();
    }

    private void startBlocking() {
        if (blocked.isEmpty()) {
            startService(new Intent(this, BlockVpnService.class)
                    .setAction(BlockVpnService.ACTION_STOP));
            BlockVpnService.running = false;
        } else {
            startService(new Intent(this, BlockVpnService.class));
            BlockVpnService.running = true;
        }
        refresh();
    }

    private void refresh() {
        boolean on = BlockVpnService.running;
        toggle.setText(on ? "STOP BLOCKING" : "START BLOCKING");
        if (all.isEmpty()) return;
        int n = blocked.size();
        status.setText(on
                ? "ON: internet is cut for " + n + " app" + (n == 1 ? "" : "s") + "."
                : "OFF: tick apps, then press Start. (" + n + " selected)");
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
            ((CheckBox) v.findViewById(R.id.check)).setChecked(blocked.contains(a.pkg));
            return v;
        }
    }
}
