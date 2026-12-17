package id.yuuz.cast;
import android.Manifest;
import android.app.Activity;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.media.projection.MediaProjectionManager;
import android.os.*;
import android.view.View;
import android.widget.*;
import java.net.*;
import java.util.*;

public class MainActivity extends Activity {
    private DirectController direct;
    private final Handler handler = new Handler(Looper.getMainLooper());
    private android.app.AlertDialog pairDialog; private CastService.PairRequest shown; private TextView state, address; private Spinner quality, orientation, captureScope; private Switch audio, vpn; private Button start, stop;
    private final int bg=0xff111418, panel=0xff20262d, mint=0xffdbe1e8, white=0xffeef4f5, gray=0xffacbac3;
    private int dp(int x){return Math.round(x*getResources().getDisplayMetrics().density);}
    private TextView text(String s,int size,int color,boolean bold){TextView t=new TextView(this);t.setText(s);t.setTextColor(color);t.setTextSize(size);if(bold)t.setTypeface(Typeface.DEFAULT,Typeface.BOLD);return t;}
    private GradientDrawable rounded(int c){GradientDrawable d=new GradientDrawable();d.setColor(c);d.setCornerRadius(dp(16));return d;}
    private void add(LinearLayout l,View v,int gap){LinearLayout.LayoutParams p=new LinearLayout.LayoutParams(-1,-2);p.bottomMargin=dp(gap);l.addView(v,p);}
    private Spinner spinner(String[] values){Spinner s=new Spinner(this);ArrayAdapter<String> a=new ArrayAdapter<>(this,android.R.layout.simple_spinner_item,values);a.setDropDownViewResource(android.R.layout.simple_spinner_dropdown_item);s.setAdapter(a);return s;}
    @Override public void onCreate(Bundle b){super.onCreate(b);getWindow().setStatusBarColor(bg);getWindow().setNavigationBarColor(bg);
        ScrollView scroll=new ScrollView(this);scroll.setFillViewport(true);scroll.setBackgroundColor(bg);LinearLayout root=new LinearLayout(this);root.setOrientation(1);root.setPadding(dp(22),dp(24),dp(22),dp(18));scroll.addView(root);setContentView(scroll);
        add(root,text("YUUZ / DIRECT BETA 4.6",12,mint,true),12);add(root,text("Cast Lite",34,white,true),4);add(root,text("Screen mirroring • Direct / USB / LAN / VPN",14,gray,false),22);
        LinearLayout card=new LinearLayout(this);card.setOrientation(1);card.setPadding(dp(16),dp(16),dp(16),dp(16));card.setBackground(rounded(panel));add(root,card,20);
        state=text("IDLE",14,mint,true);add(card,state,10);address=text("Gunakan kabel USB, Wi-Fi lokal atau hotspot laptop.",14,white,false);address.setTextIsSelectable(true);add(card,address,0);
        TextView directState=text("Direct: Wi-Fi aktif, hotspot tidak diperlukan.",13,gray,false);add(root,directState,6);
        direct=new DirectController(this,directState);
        Button findDirect=new Button(this);findDirect.setText("WI-FI DIRECT • CARI LAPTOP");findDirect.setOnClickListener(v->direct.find());add(root,findDirect,6);
        Button cutDirect=new Button(this);cutDirect.setText("PUTUS DIRECT");cutDirect.setOnClickListener(v->{stopService(new Intent(this,CastService.class));direct.disconnect();});add(root,cutDirect,10);
        Button usb=new Button(this);usb.setText("BUKA PENGATURAN USB TETHERING");usb.setOnClickListener(v->{try{startActivity(new Intent("android.settings.TETHER_SETTINGS"));}catch(Exception e){startActivity(new Intent(android.provider.Settings.ACTION_SETTINGS));}});add(root,usb,8);
        add(root,text("Kabel data: sambungkan HP, aktifkan Penambatan USB, lalu pilih USB di EXE. Tidak perlu USB debugging.",13,gray,false),18);
        add(root,text("KUALITAS VIDEO",12,gray,true),3);quality=spinner(new String[]{"Ultra Lite • 480p / 30 FPS / 2 Mbps","HD Detail • 720p / 30 FPS / hingga 8 Mbps (default)","Gaming Smooth • 720p / 60 FPS / hingga 10 Mbps","Native HD • hingga 1080p / 30 FPS / 12 Mbps","Ultra HD • 1080p / 60 FPS (berat)"});quality.setSelection(1);add(root,quality,12);
        if(Build.VERSION.SDK_INT>=34){add(root,text("IZIN BERBAGI LAYAR",12,gray,true),3);captureScope=spinner(new String[]{"Seluruh layar (rekomendasi)","Satu aplikasi (pilih di dialog Android)"});add(root,captureScope,4);add(root,text("Pilih Mobile Legends atau aplikasi yang ingin ditampilkan. Pilihan akhir ada di dialog sistem Android.",12,gray,false),12);}
        add(root,text("ORIENTASI CAPTURE",12,gray,true),3);orientation=spinner(new String[]{"Landscape (game)","Portrait"});add(root,orientation,14);
        audio=new Switch(this);audio.setText("Audio internal game");audio.setTextColor(white);audio.setChecked(true);add(root,audio,10);vpn=new Switch(this);vpn.setText("Online via VPN privat (opsional)");vpn.setTextColor(white);vpn.setChecked(false);add(root,vpn,20);
        start=new Button(this);start.setText("START MIRRORING");start.setTextColor(bg);start.setBackground(rounded(mint));start.setOnClickListener(v->begin());add(root,start,8);
        stop=new Button(this);stop.setText("STOP");stop.setOnClickListener(v->stopService(new Intent(this,CastService.class)));add(root,stop,16);
        add(root,text("Direct: aktifkan Wi-Fi HP dan laptop (tanpa router), klik F3 di EXE, cari laptop di atas, setujui pasangan. Setelah Direct terhubung lanjut ke langkah 2.\n1. USB: sambungkan kabel data dan aktifkan Penambatan USB. Wi-Fi: gunakan jaringan lokal. Online: aktifkan VPN privat di kedua perangkat.\n2. Start dan pilih satu aplikasi atau seluruh layar di dialog Android.\n3. Buka receiver Windows, pilih nama HP atau masukkan IP lokal/VPN dan tekan Connect. Setujui permintaan di HP.\n4. Buka game dan biarkan tampil. Jika memilih satu aplikasi, buka kembali aplikasi tersebut setelah menyetujui koneksi. Untuk ganti orientasi atau aplikasi, stop dan mulai lagi. Reconnect laptop tidak perlu izin capture ulang.",14,gray,false),12);
        add(root,text("VPN: bitrate awal 4 Mbps dan naik perlahan sesuai koneksi. Thermal guard: bitrate turun saat suhu naik, capture berhenti saat suhu kritis. Gunakan jaringan pribadi. Audio hanya dari aplikasi yang mengizinkan capture; layar terlindungi dapat hitam.",12,gray,false),0);
    }
    private void begin(){if(audio.isChecked()&&checkSelfPermission(Manifest.permission.RECORD_AUDIO)!=PackageManager.PERMISSION_GRANTED){requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO},1);return;} askProjection();}
    private void askProjection(){MediaProjectionManager m=(MediaProjectionManager)getSystemService(MEDIA_PROJECTION_SERVICE);boolean full=Build.VERSION.SDK_INT>=34&&captureScope!=null&&captureScope.getSelectedItemPosition()==0;startActivityForResult(full?m.createScreenCaptureIntent(android.media.projection.MediaProjectionConfig.createConfigForDefaultDisplay()):m.createScreenCaptureIntent(),2);}
    @Override public void onRequestPermissionsResult(int r,String[] p,int[] g){super.onRequestPermissionsResult(r,p,g);if(r==DirectController.PERMISSION_REQUEST){if(direct!=null)direct.permissionResult();return;}if(r==1){if(g.length==0||g[0]!=PackageManager.PERMISSION_GRANTED)audio.setChecked(false);askProjection();}}
    @Override protected void onActivityResult(int r,int result,Intent data){super.onActivityResult(r,result,data);if(r==2&&result==RESULT_OK&&data!=null){Intent i=new Intent(this,CastService.class);i.putExtra("result",result);i.putExtra("data",data);i.putExtra("quality",quality.getSelectedItemPosition());i.putExtra("portrait",orientation.getSelectedItemPosition()==1);i.putExtra("audio",audio.isChecked());i.putExtra("vpn",vpn.isChecked());startForegroundService(i);}}
    private final Runnable refresh=new Runnable(){public void run(){boolean running=CastService.running;start.setEnabled(!running);stop.setEnabled(running);quality.setEnabled(!running);orientation.setEnabled(!running);if(captureScope!=null)captureScope.setEnabled(!running);audio.setEnabled(!running);vpn.setEnabled(!running);state.setText(CastService.status);address.setText(running?Build.MANUFACTURER+" "+Build.MODEL+" • Siap ditemukan\nIP: "+ips()+"\n"+CastService.audioStatus:"USB tethering / Wi-Fi lokal. IP: "+ips());showPair();handler.postDelayed(this,700);}};
    private void showPair(){CastService.PairRequest r=CastService.pending;if(r==null){if(pairDialog!=null){pairDialog.dismiss();pairDialog=null;}shown=null;return;}if(shown==r)return;if(pairDialog!=null)pairDialog.dismiss();shown=r;pairDialog=new android.app.AlertDialog.Builder(this).setTitle("Sambungkan laptop?").setMessage("Perangkat lokal "+r.peer+" meminta melihat layar HP. Izinkan hanya laptop milikmu.").setPositiveButton("Izinkan",(d,w)->r.answer(true)).setNegativeButton("Tolak",(d,w)->r.answer(false)).setOnCancelListener(d->r.answer(false)).show();}
    @Override protected void onResume(){super.onResume();if(direct!=null)direct.refreshConnection();handler.post(refresh);}
    @Override protected void onPause(){handler.removeCallbacks(refresh);if(pairDialog!=null){pairDialog.dismiss();pairDialog=null;shown=null;}super.onPause();}
    @Override protected void onDestroy(){if(direct!=null)direct.close();super.onDestroy();}
    static boolean isVpn(InetAddress a){byte[] b=a.getAddress();return b.length==4&&(b[0]&255)==100&&(b[1]&255)>=64&&(b[1]&255)<=127;}
    static String ips(){ArrayList<String> list=new ArrayList<>();try{for(NetworkInterface n:Collections.list(NetworkInterface.getNetworkInterfaces())){if(!n.isUp()||n.isLoopback())continue;for(InetAddress a:Collections.list(n.getInetAddresses()))if(a instanceof Inet4Address&&(a.isSiteLocalAddress()||isVpn(a)))list.add(a.getHostAddress());}}catch(Exception ignored){}return list.isEmpty()?"Belum ada IP lokal":String.join(" / ",list);}
}