package pl.remotepc.mobile;

import android.app.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.*;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.provider.DocumentsContract;
import android.content.ClipboardManager;
import android.view.*;
import android.view.inputmethod.InputMethodManager;
import android.webkit.*;
import android.widget.*;
import org.json.JSONObject;
import java.io.*;
import java.util.*;

public final class MainActivity extends Activity {
    private static final String ASSETS = "https://remotepc.invalid/";
    private static final int NOTICE = 14, FOLDER = 15, PICK = 16, INSTALL_ACCESS = 17;
    private static final int BG = 0xff101012, WHITE = 0xfff6f3ef, MUTED = 0xffb7b2ae, ACCENT = 0xffff9862;
    private FrameLayout root;
    private WebView web;
    private View splash;
    private ScrollView gate;
    private TextView releaseName, detail;
    private Button install;
    private ProgressBar progress;
    private Updater updater;
    private LiveLink live;
    private String saveName="";
    private long motionNotice;
    private boolean foreground;
    static MainActivity focusedWindow;
    static boolean ownsClipboardFocus(){return focusedWindow!=null&&focusedWindow.live!=null&&!focusedWindow.live.server();}
    private String lastClipboard;
    private boolean clipboardInitialized;
    private final ClipboardManager.OnPrimaryClipChangedListener clipboardListener=this::syncClipboard;
    boolean locked(){return updater!=null&&updater.required();}
    void event(String kind, JSONObject data){
        runOnUiThread(()->{
            if(isDestroyed()||locked()||!loaded)return;
            web.evaluateJavascript("window.rpcEvent && rpcEvent("+JSONObject.quote(kind)+","+data.toString()+")",null);
        });
    }
    void motionError(String message){
        long now=SystemClock.elapsedRealtime();
        if(now-motionNotice>4000){motionNotice=now;event("error",LiveLink.object("message",message));}
    }
    private boolean clipActive(){return foreground&&hasWindowFocus()&&!locked()&&live!=null&&!live.server()&&live.usable()&&getPreferences(0).getBoolean("liveSync",false);}
    private String clipboardText(){
        ClipboardManager manager=getSystemService(ClipboardManager.class);
        ClipData c=manager.getPrimaryClip();
        if(c==null||c.getItemCount()==0||c.getItemAt(0).getText()==null)return null;
        android.os.PersistableBundle extras=c.getDescription().getExtras();
        if(extras!=null&&extras.getBoolean("android.content.extra.IS_SENSITIVE",false))return null;
        String text=c.getItemAt(0).getText().toString();
        return text.getBytes(java.nio.charset.StandardCharsets.UTF_8).length<=48000?text:null;
    }

    private boolean sensitiveClipboard(){
        ClipDescription desc=getSystemService(ClipboardManager.class).getPrimaryClipDescription();
        android.os.PersistableBundle extras=desc==null?null:desc.getExtras();
        return extras!=null&&extras.getBoolean("android.content.extra.IS_SENSITIVE",false);
    }

    private void backgroundClipboard(boolean enabled){
        Intent service=new Intent(this,ClipboardSyncService.class);
        if(!enabled){stopService(service);return;}
        try{startForegroundService(service);}
        catch(SecurityException|IllegalStateException e){
            getPreferences(0).edit().putBoolean(ClipboardPeer.BACKGROUND,false).apply();
            event("error",LiveLink.object("message","Android nie uruchomił schowka w tle."));
        }
    }

    private void syncClipboard(){
        if(!clipActive()||sensitiveClipboard())return;
        String current=clipboardText();
        if(current!=null&&current.equals(ClipboardSyncService.lastReceived)){
            lastClipboard=current;
            ClipboardSyncService.lastReceived=null;
        }
        if(!clipboardInitialized){
            lastClipboard=current;
            clipboardInitialized=true;
        }
        live.syncClipboard(current,lastClipboard);
    }

    void clipboardSent(String text){runOnUiThread(()->{
        if(clipActive()&&Objects.equals(clipboardText(),text))lastClipboard=text;
    });}

    void applySyncedClipboard(String expected,String received){runOnUiThread(()->{
        if(clipActive()&&!sensitiveClipboard()&&Objects.equals(clipboardText(),expected))setClipboard(received);
    });}

    void setClipboard(String text){runOnUiThread(()->{
        if(!clipActive())return;
        lastClipboard=text;
        clipboardInitialized=true;
        if(!text.equals(clipboardText()))
            getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("RemotePC",text));
    });}

    @Override public void onWindowFocusChanged(boolean focused){
        super.onWindowFocusChanged(focused);
        if(focused&&foreground)focusedWindow=this;else if(focusedWindow==this)focusedWindow=null;
        if(focused)syncClipboard();
    }

    private final Runnable clipboardTick=new Runnable(){public void run(){
        syncClipboard();
        if(foreground)timer.postDelayed(this,1500);
    }};
    @Override public void onSaveInstanceState(Bundle state){super.onSaveInstanceState(state);state.putString("saveName",saveName);}

    private boolean loaded, installing;
    private final Handler timer = new Handler(Looper.getMainLooper());
    private final Runnable recheck = new Runnable() {
        public void run() { updater.check(); timer.postDelayed(this, 60000); }
    };

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        root = new FrameLayout(this);
        root.setBackgroundColor(BG);
        root.setOnApplyWindowInsetsListener((v,i)->{
            v.setPadding(i.getSystemWindowInsetLeft(),i.getSystemWindowInsetTop(),
                i.getSystemWindowInsetRight(),i.getSystemWindowInsetBottom());
            return i.consumeSystemWindowInsets();
        });
        if (Build.VERSION.SDK_INT < 35) getWindow().getDecorView().setSystemUiVisibility(
            View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        setContentView(root);
        web = new WebView(this);
        web.setBackgroundColor(BG);
        root.addView(web);
        updater = new Updater(this);
        live=new LiveLink(this);
        if(state!=null)saveName=state.getString("saveName","");
        configureWeb();
        if (updater.required()) showGate();
        else if (ReleaseConfig.BASE.isEmpty()) loadUi();
        else {
            TextView wordmark = new TextView(this);
            wordmark.setText("RemotePC");
            wordmark.setGravity(Gravity.CENTER);
            wordmark.setTypeface(Typeface.DEFAULT, Typeface.BOLD);
            wordmark.setTextColor(ACCENT);
            wordmark.setTextSize(26);
            root.addView(wordmark);
            splash = wordmark;
        }
    }
    private void configureWeb() {
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        web.addJavascriptInterface(new Controls(), "Phone");
        web.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView w, WebResourceRequest r) { return true; }
            @Override public WebResourceResponse shouldInterceptRequest(WebView w, WebResourceRequest r) {
                String url = r.getUrl().toString();
                if (url.startsWith(ASSETS)) {
                    String name = url.substring(ASSETS.length());
                    String mime;
                    switch (name) {
                        case "index.html": mime="text/html"; break;
                        case "live.js": case "icons.js": case "app.js": mime="application/javascript"; break;
                        case "style.css": mime="text/css"; break;
                        case "sans.ttf": mime="font/ttf"; break;
                        default: return empty();
                    }
                    try { return new WebResourceResponse(mime,"UTF-8",getAssets().open(name)); }
                    catch(IOException ignored) { }
                }
                return empty();
            }
            private WebResourceResponse empty() {
                return new WebResourceResponse("text/plain","UTF-8",404,"Not found",Collections.emptyMap(),new ByteArrayInputStream(new byte[0]));
            }
        });
    }
    void finishCheck(){
        if (splash != null) { root.removeView(splash); splash = null; }
        if (updater.required()) showGate(); else loadUi();
    }
    private void loadUi(){ if(!loaded){loaded=true;web.loadUrl(ASSETS+"index.html");} }
    @Override public void onResume(){super.onResume();foreground=true;if(hasWindowFocus())focusedWindow=this;if(getPreferences(0).getBoolean(ClipboardPeer.BACKGROUND,false)&&new ClipboardPeer(this).allowed())backgroundClipboard(true);getSystemService(ClipboardManager.class).addPrimaryClipChangedListener(clipboardListener);timer.removeCallbacks(clipboardTick);timer.postDelayed(clipboardTick,4500);if(live!=null)live.active(true);if(updater!=null){updater.check();timer.removeCallbacks(recheck);timer.postDelayed(recheck,60000);reportPermissions();}}
    @Override public void onPause(){foreground=false;if(focusedWindow==this)focusedWindow=null;getSystemService(ClipboardManager.class).removePrimaryClipChangedListener(clipboardListener);timer.removeCallbacks(clipboardTick);if(live!=null)live.active(false);timer.removeCallbacks(recheck);super.onPause();}
    @Override public void onDestroy(){timer.removeCallbacksAndMessages(null);if(live!=null)live.close();if(updater!=null)updater.close();if(web!=null){web.removeJavascriptInterface("Phone");root.removeView(web);web.destroy();}super.onDestroy();}
    @Override public void onBackPressed(){
        if(updater.required())return;
        web.evaluateJavascript("typeof rpcBack==='function' && rpcBack()",r->{if(!"true".equals(r)&&!updater.required())finish();});
    }
    private void whenUnlocked(Runnable work){runOnUiThread(()->{if(!isDestroyed()&&!updater.required())work.run();});}
    void githubAccessResult(String text){
        if(updater.required()&&gate!=null)message(text);
        else Toast.makeText(this,text,Toast.LENGTH_LONG).show();
    }
    private void githubAccess(){
        EditText token=new EditText(this);
        token.setSingleLine(true);
        token.setInputType(android.text.InputType.TYPE_CLASS_TEXT|android.text.InputType.TYPE_TEXT_VARIATION_PASSWORD);
        token.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO);
        token.setHint("github_pat_…");
        AlertDialog dialog=new AlertDialog.Builder(this)
            .setTitle("Aktualizacje GitHub")
            .setMessage("Podaj token ograniczony do repozytorium RemotePC z dostępem Contents: Read-only.")
            .setView(token).setNegativeButton("Anuluj",null)
            .setNeutralButton("Usuń token",(d,which)->updater.setToken(""))
            .setPositiveButton("Zapisz",null).create();
        dialog.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        dialog.show();
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener(v->{
            String value=token.getText().toString().trim();
            if(!value.matches("github_pat_[A-Za-z0-9_]{20,250}")){
                token.setError("Wpisz token GitHub z ograniczonym dostępem.");
                return;
            }
            token.setText("");dialog.dismiss();updater.setToken(value);
        });
    }
    private void ssh(String user,int port,boolean copy){
        String address=live.sshAddress();
        if(!foreground||!address.matches("[0-9.]+"))return;
        if(!user.matches("[A-Za-z0-9_][A-Za-z0-9_.-]{0,62}")||port<1||port>65535){
            event("error",LiveLink.object("message","Podaj nazwę użytkownika SSH i port od 1 do 65535."));
            return;
        }
        String target=user+"@"+address;
        if(!copy){
            try{
                startActivity(new Intent(Intent.ACTION_VIEW,Uri.parse("ssh://"+target+":"+port)));
                return;
            }catch(ActivityNotFoundException ignored){}
        }
        getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("SSH","ssh -p "+port+" "+target));
        event("notice",LiveLink.object("message",copy?"Skopiowano polecenie SSH.":"Brak klienta SSH. Skopiowano polecenie do schowka."));
    }
    public final class Controls {
        @JavascriptInterface public void githubAccess(){whenUnlocked(()->MainActivity.this.githubAccess());}
        @JavascriptInterface public void remoteState(){whenUnlocked(()->live.state());}
        @JavascriptInterface public void pair(String code,String ip){whenUnlocked(()->live.pair(code,ip));}
        @JavascriptInterface public void pairDevice(String code,String address,String role){whenUnlocked(()->{clipboardInitialized=false;live.pair(code,address,role);});}
        @JavascriptInterface public void selectDevice(String id){whenUnlocked(()->{clipboardInitialized=false;live.select(id);});}
        @JavascriptInterface public void forget(){whenUnlocked(()->{clipboardInitialized=false;live.forget();});}
        @JavascriptInterface public void remote(String op,String json){whenUnlocked(()->{
            if(!foreground||json.length()>90000)return;
            switch(op){
                case "move":case "click":case "paste":case "apps":case "files":case "launch":case "stop":case "power":
                case "tasks":case "launchEntry":case "terminate":case "deviceInfo":
                case "serverMetrics":case "serverServices":case "serverLogs":case "serverControl":case "serverFolders":
                    live.action(op,json);break;
                case "clipSet":case "clipGet":
                    if(getPreferences(0).getBoolean("liveSync",false))live.action(op,json);break;
            }
        });}
        @JavascriptInterface public void openSsh(String user,int port,boolean copy){whenUnlocked(()->ssh(user,port,copy));}
        @JavascriptInterface public void sync(boolean enabled){whenUnlocked(()->{
            getPreferences(0).edit().putBoolean("liveSync",enabled).apply();
            clipboardInitialized=false;live.state();syncClipboard();
        });}
        @JavascriptInterface public void addClipboardTile(){whenUnlocked(()->{
            if(Build.VERSION.SDK_INT<33){
                event("error",LiveLink.object("message","Otwórz edycję szybkich ustawień i dodaj kafelek „Wyślij schowek na PC”."));
                return;
            }
            StatusBarManager status=getSystemService(StatusBarManager.class);
            try{
                status.requestAddTileService(new ComponentName(MainActivity.this,ClipboardTile.class),
                    "Wyślij schowek na PC",
                    android.graphics.drawable.Icon.createWithResource(MainActivity.this,
                        getResources().getIdentifier("ic_clipboard_send","drawable",getPackageName())),
                    getMainExecutor(),result->{
                        if(result==StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED||result==StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED)
                            event("notice",LiveLink.object("message","Kafelek jest w szybkich ustawieniach Androida."));
                    });
            }catch(RuntimeException error){
                event("error",LiveLink.object("message","Otwórz edycję szybkich ustawień i dodaj kafelek ręcznie."));
            }
        });}
        @JavascriptInterface public void setBackgroundClipboard(boolean enabled){whenUnlocked(()->{
            if(enabled&&!live.paired())return;
            getPreferences(0).edit().putBoolean(ClipboardPeer.BACKGROUND,enabled).apply();
            backgroundClipboard(enabled);
            live.state();
        });}
        @JavascriptInterface public void wake(){whenUnlocked(()->live.wake());}
        @JavascriptInterface public void cancelFile(){whenUnlocked(()->live.cancelFile());}
        @JavascriptInterface public void clearFolder(){whenUnlocked(()->{
            for(UriPermission permission:getContentResolver().getPersistedUriPermissions()){
                try{releaseFolder(permission);}catch(SecurityException ignored){}
            }
            reportPermissions();
        });}
        @JavascriptInterface public void ownClipboard(){whenUnlocked(()->{
            if(!clipActive())return;
            String value=clipboardText();
            event(value==null?"error":"localClip",value==null?LiveLink.object("message","Brak tekstu w schowku telefonu."):LiveLink.object("text",value));
        });}
        @JavascriptInterface public void receive(String name){whenUnlocked(()->{
            if(!live.usable()||name.isEmpty()||name.startsWith(".")||name.contains("/")||name.contains("\\"))return;
            for(UriPermission permission:getContentResolver().getPersistedUriPermissions()){
                if(!permission.isWritePermission())continue;
                Uri tree=permission.getUri();
                try{
                    Uri parent=DocumentsContract.buildDocumentUriUsingTree(tree,DocumentsContract.getTreeDocumentId(tree));
                    Uri target=DocumentsContract.createDocument(getContentResolver(),parent,"application/octet-stream",name);
                    if(target!=null){live.file(target,name,false,true);return;}
                }catch(Exception ignored){}
            }
            saveName=name;
            openPicker(new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType("application/octet-stream").putExtra(Intent.EXTRA_TITLE,name),18);
        });}

        @JavascriptInterface public void refreshPermissions(){whenUnlocked(()->reportPermissions());}
        @JavascriptInterface public void notifyAccess(){whenUnlocked(()->{
            if(Build.VERSION.SDK_INT>=33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=PackageManager.PERMISSION_GRANTED) {
                if(getPreferences(0).getBoolean("askedNotify",false)&&!shouldShowRequestPermissionRationale("android.permission.POST_NOTIFICATIONS")){
                    startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE,getPackageName()));
                } else {
                    getPreferences(0).edit().putBoolean("askedNotify",true).apply();
                    requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},NOTICE);
                }
            } else if(!getSystemService(NotificationManager.class).areNotificationsEnabled()){
                startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE,getPackageName()));
            } else reportPermissions();
        });}
        @JavascriptInterface public void folder(){whenUnlocked(()->openPicker(new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION|Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION),FOLDER));}
        @JavascriptInterface public void pickFile(){whenUnlocked(()->openPicker(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE),PICK));}
    }
    private void openPicker(Intent intent,int code){try{startActivityForResult(intent,code);}catch(ActivityNotFoundException e){Toast.makeText(this,"Brak systemowego selektora plików.",Toast.LENGTH_LONG).show();}}
    private void reportPermissions(){
        if(!loaded||updater.required())return;
        String folder="";
        for(UriPermission p:getContentResolver().getPersistedUriPermissions()){
            if(!p.isWritePermission())continue;
            Uri tree=p.getUri();
            folder="Wybrany folder";
            try{
                Uri document=DocumentsContract.buildDocumentUriUsingTree(tree,DocumentsContract.getTreeDocumentId(tree));
                try(Cursor c=getContentResolver().query(document,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
                    if(c!=null&&c.moveToFirst()&&!c.isNull(0))folder=c.getString(0);
                }
            }catch(RuntimeException ignored){}
            break;
        }
        boolean enabled=getSystemService(NotificationManager.class).areNotificationsEnabled();
        JSONObject json=LiveLink.object("notifications",enabled);
        try{json.put("folder",!folder.isEmpty()).put("folderName",folder);}catch(org.json.JSONException ignored){}
        web.evaluateJavascript("window.rpcPermissions && rpcPermissions("+JSONObject.quote(json.toString())+")",null);
    }
    private void releaseFolder(UriPermission permission){
        int flags=(permission.isReadPermission()?Intent.FLAG_GRANT_READ_URI_PERMISSION:0)
            |(permission.isWritePermission()?Intent.FLAG_GRANT_WRITE_URI_PERMISSION:0);
        getContentResolver().releasePersistableUriPermission(permission.getUri(),flags);
    }
    @Override public void onRequestPermissionsResult(int code,String[] p,int[] g){super.onRequestPermissionsResult(code,p,g);reportPermissions();}
    @Override public void onActivityResult(int request,int result,Intent data){
        super.onActivityResult(request,result,data);
        if(request==INSTALL_ACCESS){
            if(updater.required()&&getPackageManager().canRequestPackageInstalls())beginInstall();
            else if(updater.required())message("Aby zainstalować pobrany pakiet, zezwól RemotePC na instalowanie aplikacji.");
            return;
        }
        if(updater.required()||result!=RESULT_OK||data==null||data.getData()==null)return;
        Uri uri=data.getData();
        if(request==FOLDER){
            int flags=data.getFlags()&(Intent.FLAG_GRANT_READ_URI_PERMISSION|Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
            try{
                if((flags&Intent.FLAG_GRANT_WRITE_URI_PERMISSION)==0)throw new SecurityException();
                getContentResolver().takePersistableUriPermission(uri,flags);
                for(UriPermission p:getContentResolver().getPersistedUriPermissions())if(!p.getUri().equals(uri))
                    releaseFolder(p);
            }catch(SecurityException e){Toast.makeText(this,"Nie udało się zapisać dostępu do folderu.",Toast.LENGTH_LONG).show();}
            reportPermissions();
        }else if(request==18&&!saveName.isEmpty()){
            live.file(uri,saveName,false,true);saveName="";
        }else if(request==PICK){
            String name="Wybrany plik";
            try(Cursor c=getContentResolver().query(uri,new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
                if(c!=null&&c.moveToFirst()&&!c.isNull(0))name=c.getString(0);
            }catch(RuntimeException ignored){}
            if(live.paired()){live.file(uri,name,true,false);return;}
            web.evaluateJavascript("window.rpcFile && rpcFile("+JSONObject.quote(name)+")",null);
        }
    }
    private int dp(int n){return Math.round(getResources().getDisplayMetrics().density*n);}
    private TextView label(LinearLayout box,String s,int size,int color){
        TextView t=new TextView(this);t.setText(s);t.setTextColor(color);t.setTextSize(size);box.addView(t);
        t.setPadding(0,dp(6),0,dp(6));return t;
    }
    void showGate(){
        if(isDestroyed())return;
        if(gate==null){
            ((InputMethodManager)getSystemService(INPUT_METHOD_SERVICE)).hideSoftInputFromWindow(web.getWindowToken(),0);
            web.setVisibility(View.GONE);
            gate=new ScrollView(this);gate.setBackgroundColor(BG);gate.setFillViewport(true);
            LinearLayout panel=new LinearLayout(this);panel.setOrientation(LinearLayout.VERTICAL);panel.setGravity(Gravity.CENTER_VERTICAL);
            panel.setPadding(dp(26),dp(32),dp(26),dp(32));gate.addView(panel);root.addView(gate);
            TextView mark=label(panel,"RemotePC",21,ACCENT);mark.setTypeface(Typeface.DEFAULT,Typeface.BOLD);
            releaseName=label(panel,"",13,MUTED);releaseName.setPadding(0,dp(34),0,dp(4));
            label(panel,"Zainstaluj aktualizację",34,WHITE);
            detail=label(panel,"",16,MUTED);detail.setPadding(0,dp(8),0,dp(18));
            progress=new ProgressBar(this,null,android.R.attr.progressBarStyleHorizontal);progress.setProgressTintList(ColorStateList.valueOf(ACCENT));
            panel.addView(progress);progress.setVisibility(View.GONE);
            install=new Button(this);install.setText("Pobierz i zainstaluj");install.setAllCaps(false);install.setTextColor(BG);
            GradientDrawable shape=new GradientDrawable();shape.setColor(ACCENT);shape.setCornerRadius(dp(14));install.setBackground(shape);
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,dp(52));lp.topMargin=dp(12);panel.addView(install,lp);
            install.setOnClickListener(v->beginInstall());
            Button github=new Button(this);
            github.setText("Dostęp do GitHuba");github.setAllCaps(false);
            github.setOnClickListener(v->githubAccess());panel.addView(github);
            message("Do dalszego korzystania z RemotePC potrzebna jest nowsza wersja aplikacji.");
        }
        releaseName.setText("WYMAGANA WERSJA   /   "+updater.versionLabel());
    }
    private void beginInstall(){
        if(installing||!updater.required())return;
        if(!getPackageManager().canRequestPackageInstalls()){
            try{startActivityForResult(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,Uri.parse("package:"+getPackageName())),INSTALL_ACCESS);}
            catch(ActivityNotFoundException e){message("W ustawieniach Androida zezwól RemotePC na instalowanie aplikacji.");}
            return;
        }
        installing=true;install.setEnabled(false);progress.setVisibility(View.VISIBLE);progress.setIndeterminate(true);
        detail.setText("Przygotowywanie aktualizacji…");updater.download();
    }
    void bytes(int percentage){if(gate!=null&&installing){progress.setIndeterminate(false);progress.setProgress(percentage);detail.setText("Pobieranie aktualizacji · "+percentage+"%");}}
    void message(String s){if(gate==null)return;installing=false;detail.setText(s);install.setEnabled(true);progress.setVisibility(View.GONE);}
    void launchInstaller(){
        if(isDestroyed())return;
        message("Dokończ instalację w oknie Androida. Po anulowaniu możesz spróbować ponownie.");
        try{Uri uri=UpdateFile.URI;Intent i=new Intent(Intent.ACTION_VIEW).setDataAndType(uri,UpdateFile.MIME)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);i.setClipData(ClipData.newRawUri("RemotePC",uri));startActivity(i);}
        catch(ActivityNotFoundException|SecurityException e){message("Android nie otworzył instalatora. Sprawdź uprawnienie do instalowania aplikacji.");}
    }
}

