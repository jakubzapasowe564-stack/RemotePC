package pl.remotepc.mobile;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.os.PersistableBundle;
import android.view.Gravity;
import android.widget.TextView;

/** Internal destination of the user's explicit Quick Settings or notification tap. */
public final class SendCopiedTextActivity extends ShareClipboardActivity {
    private boolean handled;

    @Override protected void handleText() {
        TextView title=new TextView(this);
        title.setText("RemotePC · wysyłanie schowka");
        title.setTextSize(17);
        title.setGravity(Gravity.CENTER);
        title.setMinHeight(Math.round(84*getResources().getDisplayMetrics().density));
        setContentView(title);
        title.postDelayed(()->{
            if (!handled&&!isFinishing()) {
                handled=true;
                done("Android nie udostępnił schowka. Spróbuj ponownie.");
            }
        },2200);
    }

    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused&&!handled) getWindow().getDecorView().postDelayed(this::copyFocused,100);
    }

    private void copyFocused() {
        if (handled||isFinishing()||!hasWindowFocus()) return;
        handled=true;
        try {
            ClipData clip=getSystemService(ClipboardManager.class).getPrimaryClip();
            if (clip==null||clip.getItemCount()==0) {
                done("Schowek telefonu jest pusty.");
                return;
            }
            PersistableBundle extras=clip.getDescription().getExtras();
            if (extras!=null&&extras.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE,false)) {
                done("Ten tekst został oznaczony jako poufny.");
                return;
            }
            receive(clip.getItemAt(0).getText(),false);
        } catch(SecurityException error) {
            done("Android odmówił odczytu schowka.");
        }
    }
}
