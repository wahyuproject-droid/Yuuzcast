package id.yuuz.cast;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.*;
import android.content.pm.PackageManager;
import android.net.wifi.WpsInfo;
import android.net.wifi.p2p.*;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.widget.ArrayAdapter;
import android.widget.TextView;
import java.util.ArrayList;

/** Standard Android Wi-Fi P2P. The OS negotiates and authenticates the link;
 * screen capture and viewer consent remain separate in CastService. */
final class DirectController implements AutoCloseable {
    static final int PERMISSION_REQUEST = 46;
    private final Activity activity;
    private final TextView status;
    private final WifiP2pManager manager;
    private WifiP2pManager.Channel channel;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final ArrayList<WifiP2pDevice> peers = new ArrayList<>();
    private ArrayAdapter<String> adapter;
    private AlertDialog picker;
    private boolean registered, closed, scanning, linked, reverse;
    private final BroadcastReceiver receiver = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            if (!hasPermission() || channel == null || closed) return;
            String action = intent.getAction();
            if (WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION.equals(action) && scanning) refreshPeers();
            if (WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION.equals(action)
                    || WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION.equals(action)) refreshConnection();
        }
    };
    DirectController(Activity activity, TextView status) {
        this.activity = activity;
        this.status = status;
        manager = (WifiP2pManager)activity.getSystemService(Context.WIFI_P2P_SERVICE);
        if (manager == null || !activity.getPackageManager().hasSystemFeature(PackageManager.FEATURE_WIFI_DIRECT)) {
            show("Direct tidak didukung HP ini; LAN/USB tetap tersedia.");
            return;
        }
        channel = manager.initialize(activity, activity.getMainLooper(), () -> {
            channel = null; show("Wi-Fi Direct terputus; buka ulang aplikasi.");
        });
        IntentFilter filter = new IntentFilter();
        filter.addAction(WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION);
        filter.addAction(WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION);
        filter.addAction(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION);
        if (Build.VERSION.SDK_INT >= 33) activity.registerReceiver(receiver, filter, Context.RECEIVER_EXPORTED);
        else activity.registerReceiver(receiver, filter);
        registered = true;
        if (hasPermission()) refreshConnection();
    }
    private String permission() {
        return Build.VERSION.SDK_INT >= 33 ? Manifest.permission.NEARBY_WIFI_DEVICES : Manifest.permission.ACCESS_FINE_LOCATION;
    }
    private boolean hasPermission() { return activity.checkSelfPermission(permission()) == PackageManager.PERMISSION_GRANTED; }
    void find() {
        if (channel == null || closed) { show("Wi-Fi Direct belum tersedia."); return; }
        if (!hasPermission()) {
            activity.requestPermissions(new String[]{permission()}, PERMISSION_REQUEST);
            return;
        }
        new AlertDialog.Builder(activity).setTitle("Mode Direct").setItems(new String[]{"HP sebagai host (compatibility)","Laptop sebagai host"}, (d,i)->{if(i==0) host();else openPicker();}).show();
    }
    void permissionResult() {
        if (hasPermission()) find();
        else show("Izin perangkat di sekitar diperlukan untuk Direct.");
    }
    private void show(String s) { if (!closed) status.setText(s); }
    private String reason(int code) {
        if (code == WifiP2pManager.P2P_UNSUPPORTED) return "tidak didukung driver/perangkat";
        if (code == WifiP2pManager.BUSY) return "perangkat sibuk; matikan hotspot, lalu coba lagi";
        return "kode " + code + "; cek Wi-Fi dan pengaturan lokasi";
    }
    private void host() {
        reverse=true;
        try {
            manager.createGroup(channel,new WifiP2pManager.ActionListener(){
                public void onSuccess(){show("Grup Direct dibuat. Buka daftar Wi-Fi Windows."); handler.postDelayed(()->showGroup(),1000); }
                public void onFailure(int code){show("Gagal membuat grup: "+reason(code));showGroup();}
            });
        } catch(RuntimeException e){show("Direct: "+e.getMessage());}
    }
    private void showGroup(){
        if(closed || channel==null || !hasPermission())return;
        manager.requestGroupInfo(channel,g->{
            if(closed)return;
            if(g==null || !g.isGroupOwner()){show("Grup belum tersedia. Coba ulang setelah Wi-Fi aktif.");return;}
            new AlertDialog.Builder(activity).setTitle("Direct compatibility")
                .setMessage("Di Windows pilih jaringan "+g.getNetworkName()+" dengan sandi "+g.getPassphrase()+". Tidak perlu hotspot manual. Setelah tersambung, mulai mirroring dan gunakan EXE biasa tanpa F3.")
                .setPositiveButton("OK",null).show();
        });
    }
    private void openPicker() {
        reverse=false;
        if (picker != null) picker.dismiss();
        peers.clear();
        adapter = new ArrayAdapter<>(activity, android.R.layout.simple_list_item_1, new ArrayList<String>());
        picker = new AlertDialog.Builder(activity).setTitle("Pilih laptop Wi-Fi Direct")
                .setAdapter(adapter, (dialog, index) -> { if(index < peers.size()) connect(peers.get(index)); })
                .setNegativeButton("Tutup", null)
                .setNeutralButton("Pengaturan Wi-Fi", (d,w) -> activity.startActivity(new Intent(Settings.ACTION_WIFI_SETTINGS)))
                .create();
        picker.setOnDismissListener(dialog -> { scanning = false; handler.removeCallbacks(poll); });
        picker.show();
        scanning = true;
        show("Mencari perangkat. Aktifkan Direct (F3) pada EXE dahulu.");
        try {
            manager.discoverPeers(channel, new WifiP2pManager.ActionListener() {
                public void onSuccess() { if(scanning) refreshPeers(); }
                public void onFailure(int code) { show("Pencarian gagal: "+reason(code)); }
            });
        } catch (RuntimeException e) { show("Pencarian gagal: "+e.getMessage()); }
        handler.postDelayed(poll, 1300);
    }
    private final Runnable poll = new Runnable() {
        @Override public void run() {
            if (!scanning || closed) return;
            refreshPeers();
            handler.postDelayed(this, 1800);
        }
    };
    private void refreshPeers() {
        if (!scanning || !hasPermission() || channel == null) return;
        try {
            manager.requestPeers(channel, list -> {
                if (!scanning || adapter == null) return;
                peers.clear(); peers.addAll(list.getDeviceList());
                adapter.setNotifyOnChange(false); adapter.clear();
                for (WifiP2pDevice peer : peers) {
                    String name = peer.deviceName == null || peer.deviceName.isEmpty() ? "Perangkat Wi-Fi Direct" : peer.deviceName;
                    adapter.add(name);
                }
                adapter.notifyDataSetChanged();
                if (peers.isEmpty()) show("Belum ditemukan. Pastikan Wi-Fi aktif, hotspot mati, dan EXE Direct aktif.");
                else show("Pilih nama laptop milikmu.");
            });
        } catch (RuntimeException e) { show("Discovery: "+e.getMessage()); }
    }
    private void connect(WifiP2pDevice peer) {
        if (channel == null || !hasPermission()) return;
        scanning = false; handler.removeCallbacks(poll);
        WifiP2pConfig config = new WifiP2pConfig();
        config.deviceAddress = peer.deviceAddress;
        config.wps.setup = WpsInfo.PBC;
        config.groupOwnerIntent = 0;
        show("Meminta koneksi ke "+peer.deviceName+"; setujui dialog pasangan.");
        try {
            manager.connect(channel, config, new WifiP2pManager.ActionListener() {
                public void onSuccess() { refreshConnection(); }
                public void onFailure(int code) { show("Koneksi Direct gagal: "+reason(code)); }
            });
        } catch (RuntimeException e) { show("Koneksi Direct gagal: "+e.getMessage()); }
    }
    void refreshConnection() {
        if (!hasPermission() || channel == null || closed) return;
        try {
            manager.requestConnectionInfo(channel, info -> {
                if (info != null && info.groupFormed) {
                    linked = true;
                    show(reverse?"Grup Direct HP aktif. Sambungkan Windows ke jaringan Direct, lalu START MIRRORING.":"Direct terhubung. Tekan START MIRRORING, lalu pilih HP di EXE.");
                } else if(linked) {
                    linked = false; show("Direct terputus. Cari laptop lagi.");
                }
            });
        } catch (RuntimeException ignored) {}
    }
    void disconnect() {
        if (channel == null || !hasPermission()) return;
        reverse=false; scanning = false; handler.removeCallbacks(poll);
        try {
            manager.cancelConnect(channel, null);
            manager.removeGroup(channel, new WifiP2pManager.ActionListener(){
                public void onSuccess(){show("Direct diputus.");}
                public void onFailure(int code){show("Tidak dapat memutus Direct: "+reason(code));}
            });
        } catch(RuntimeException e){show("Direct: "+e.getMessage());}
    }
    @Override public void close() {
        closed = true; scanning = false; handler.removeCallbacks(poll);
        if(picker != null) picker.dismiss();
        if(registered) activity.unregisterReceiver(receiver);
        if(channel != null) channel.close();
    }
}
