package pl.remotepc.mobile;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Intent;
import android.os.Bundle;
import android.view.Gravity;
import android.widget.TextView;
import android.widget.Toast;
import java.nio.charset.StandardCharsets;

public class ShareClipboardActivity extends Activity {
    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        handleText();
    }

    protected void handleText() {
        Intent intent=getIntent();
        CharSequence value=null;
        if ("text/plain".equals(intent.getType())) {
            if (Intent.ACTION_SEND.equals(intent.getAction()))value=intent.getCharSequenceExtra(Intent.EXTRA_TEXT);
            if (Intent.ACTION_PROCESS_TEXT.equals(intent.getAction()))value=intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT);
        }
        receive(value,true);
    }

    protected final void receive(CharSequence value,boolean confirm) {
        ClipboardPeer pc=new ClipboardPeer(this);
        if (value==null||value.length()==0||value.length()>48000) { done("Brak tekstu do wysłania lub przekroczono limit."); return; }
        String text=value.toString();
        if (text.getBytes(StandardCharsets.UTF_8).length>48000) { done("Limit tekstu to 48 kB."); return; }
        if (!pc.allowed()) { done("Otwórz aktualne RemotePC i sparuj komputer."); return; }

        String token=pc.token();
        if(!confirm){send(pc,token,text);return;}
        new AlertDialog.Builder(this)
            .setTitle("Wyślij do schowka PC")
            .setMessage("Komputer: "+pc.name()+"\nDługość tekstu: "+text.length()+" znaków.")
            .setNegativeButton("Anuluj",(dialog,which)->finish())
            .setPositiveButton("Wyślij",(dialog,which)->send(pc,token,text))
            .setOnCancelListener(dialog->finish()).show();
    }

    private void send(ClipboardPeer pc,String token,String text) {
        TextView progress=new TextView(this);
        progress.setText("Wysyłanie tekstu do komputera…");
        progress.setTextSize(17);
        progress.setGravity(Gravity.CENTER);
        setContentView(progress);
        new Thread(()->{
            String result;
            try {
                try(LanWire link=connect(pc)){
                    pc.exchange(link,token,"clipSet","text",text);
                }
                result="Wysłano do schowka na komputerze.";
            }catch(Exception e){result="Nie wysłano tekstu. Sprawdź połączenie z komputerem.";}
            String message=result;
            runOnUiThread(()->done(message));
        },"share-clipboard").start();
    }

    private static LanWire connect(ClipboardPeer pc)throws Exception{
        try{return pc.connect(false);}catch(Exception e){return pc.connect(true);}
    }

    protected final void done(String message) {
        if (isDestroyed()) return;
        Toast.makeText(this,message,Toast.LENGTH_LONG).show();
        finish();
    }
}
