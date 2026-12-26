package yin.wallet;

import android.app.Activity;
import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.MutableContextWrapper;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.os.PersistableBundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.LinearLayout;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.json.JSONObject;

/**
 * A window for the wallet's page. The wallet itself is the WebAssembly in the
 * page, made from wallet/src. This class keeps its data, carries its questions
 * to the node, and never sees a key: what is secret comes here encrypted.
 */
public final class MainActivity extends Activity {
    /** Nobody can own a name that ends in .invalid, so this never leaves the phone. */
    private static final String HOST = "wallet.yin.invalid";
    private static final int MOST = 16 << 20;
    private static final Map<String, String> TYPES = Map.of(
            "html", "text/html", "css", "text/css", "js", "text/javascript", "wasm", "application/wasm",
            "woff2", "font/woff2");

    /**
     * What stays when Android makes the window anew, as it does when dark mode
     * begins. Somebody may be writing down a phrase that is not saved yet.
     */
    private static final class Held {
        final MutableContextWrapper context;
        final ExecutorService network = Executors.newFixedThreadPool(4);
        final WebView web;
        volatile MainActivity window;
        volatile boolean secret;

        Held(MainActivity window) {
            this.window = window;
            context = new MutableContextWrapper(window);
            web = new WebView(context);
        }
    }

    private Held held;
    private WebView web;

    @Override
    @SuppressWarnings("deprecation") // There is no other way without a library.
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        held = (Held) getLastNonConfigurationInstance();
        boolean fresh = held == null;
        if (fresh) {
            held = new Held(this);
        }
        held.window = this;
        held.context.setBaseContext(this);
        web = held.web;
        web.setBackgroundColor(getColor(R.color.page));
        if (fresh) {
            open();
        }
        setContentView(layout());
        keepSecret(held.secret);
        goBackInThePage();
    }

    @Override
    @SuppressWarnings("deprecation")
    public Object onRetainNonConfigurationInstance() {
        ((ViewGroup) web.getParent()).removeView(web);
        return held;
    }

    private void open() {
        boolean debuggable = (getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0;
        WebView.setWebContentsDebuggingEnabled(debuggable);
        // No other app may lay a window over a button that signs.
        web.setFilterTouchesWhenObscured(true);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        web.setWebViewClient(new Page(held));
        web.addJavascriptInterface(new Phone(held), "YinPhone");
        web.loadUrl("https://" + HOST + "/app.html");
    }

    /** The page fills the space between the bars and the keyboard. */
    @SuppressWarnings("deprecation") // Android 15 does by itself what older ones have to be told.
    private View layout() {
        LinearLayout all = new LinearLayout(this);
        all.setOrientation(LinearLayout.VERTICAL);
        all.setBackgroundColor(getColor(R.color.page));
        View bar = new View(this);
        bar.setBackgroundColor(getColor(R.color.header));
        all.addView(bar, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0));
        all.addView(web, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1));
        getWindow().setDecorFitsSystemWindows(false);
        all.setOnApplyWindowInsetsListener((view, given) -> {
            Insets i = given.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            view.setPadding(i.left, 0, i.right, i.bottom);
            bar.getLayoutParams().height = i.top;
            bar.requestLayout();
            return WindowInsets.CONSUMED;
        });
        int lightBars = WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        all.post(() -> {
            WindowInsetsController c = getWindow().getInsetsController();
            if (c != null) {
                // The status bar lies on the dark header, the other one on the page.
                c.setSystemBarsAppearance(0, WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS);
                c.setSystemBarsAppearance(getResources().getBoolean(R.bool.light) ? lightBars : 0, lightBars);
            }
        });
        return all;
    }

    private void goBackInThePage() {
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(0, this::goBack);
        }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        goBack();
    }

    private void goBack() {
        web.evaluateJavascript("window.yinBack && yinBack()", answer -> {
            if (!"true".equals(answer)) {
                moveTaskToBack(true);
            }
        });
    }

    @Override
    protected void onDestroy() {
        if (!isChangingConfigurations()) {
            held.network.shutdownNow();
            web.destroy();
        }
        super.onDestroy();
    }

    /** Keeps the screen out of screenshots and the list of recent apps. */
    private void keepSecret(boolean on) {
        int flag = WindowManager.LayoutParams.FLAG_SECURE;
        getWindow().setFlags(on ? flag : 0, flag);
    }

    /** Gives the page its own files and nothing else. */
    private static final class Page extends WebViewClient {
        private final Held held;

        Page(Held held) {
            this.held = held;
        }

        @Override
        public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
            String path = request.getUrl().getPath();
            if (HOST.equals(request.getUrl().getHost()) && path != null && path.matches("/(fonts/)?[a-z_]+\\.[a-z0-9]+")) {
                String type = TYPES.get(path.substring(path.indexOf('.') + 1));
                try {
                    return new WebResourceResponse(type, type.startsWith("text/") ? "utf-8" : null, held.window.getAssets().open("page" + path));
                } catch (IOException | NullPointerException e) {
                    // There is no such file.
                }
            }
            return new WebResourceResponse("text/plain", "utf-8", 404, "Not Found", Map.of(), new ByteArrayInputStream(new byte[0]));
        }

        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return true;
        }

        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            // The page has crashed. A new start finds the wallet as it was saved.
            MainActivity window = held.window;
            window.finish();
            window.startActivity(window.getIntent());
            return true;
        }
    }

    /** What the page can ask of the phone. It calls these on a thread of its own. */
    private static final class Phone {
        private final Held held;
        private final SharedPreferences kept;

        Phone(Held held) {
            this.held = held;
            kept = held.window.getApplicationContext().getSharedPreferences("wallet", MODE_PRIVATE);
        }

        @JavascriptInterface
        public String load() {
            return kept.getString("store", "");
        }

        /** Returns whether it is on the disk, since a signature must not leave before its count is. */
        @JavascriptInterface
        public boolean save(String store) {
            return kept.edit().putString("store", store).commit();
        }

        @JavascriptInterface
        public void ask(int id, String url, String body) {
            held.network.execute(() -> {
                String answer = null;
                try {
                    answer = post(url, body);
                } catch (IOException | RuntimeException e) {
                    // The page takes null for silence.
                }
                String script = "yinAnswer(" + id + "," + (answer == null ? "null" : JSONObject.quote(answer)) + ")";
                held.window.runOnUiThread(() -> held.web.evaluateJavascript(script, null));
            });
        }

        @JavascriptInterface
        public void copy(String text) {
            ClipData clip = ClipData.newPlainText("Yin", text);
            if (held.secret) {
                PersistableBundle extras = new PersistableBundle();
                extras.putBoolean(Build.VERSION.SDK_INT >= 33 ? ClipDescription.EXTRA_IS_SENSITIVE
                        : "android.content.extra.IS_SENSITIVE", true);
                clip.getDescription().setExtras(extras);
            }
            MainActivity window = held.window;
            window.runOnUiThread(() -> window.getSystemService(ClipboardManager.class).setPrimaryClip(clip));
        }

        /** The page says whether it shows the phrase or a key. */
        @JavascriptInterface
        public void secret(boolean on) {
            held.secret = on;
            held.window.runOnUiThread(() -> held.window.keepSecret(on));
        }
    }

    private static String post(String url, String body) throws IOException {
        if (!(new URL(url).openConnection() instanceof HttpURLConnection c)) {
            throw new IOException("not an HTTP address");
        }
        try {
            c.setConnectTimeout(10000);
            c.setReadTimeout(15000);
            c.setInstanceFollowRedirects(false);
            c.setRequestMethod("POST");
            c.setRequestProperty("Content-Type", "application/json");
            c.setDoOutput(true);
            try (OutputStream out = c.getOutputStream()) {
                out.write(body.getBytes(StandardCharsets.UTF_8));
            }
            ByteArrayOutputStream all = new ByteArrayOutputStream();
            try (InputStream in = c.getInputStream()) {
                byte[] part = new byte[1 << 16];
                for (int n; (n = in.read(part)) > 0; ) {
                    all.write(part, 0, n);
                    if (all.size() > MOST) {
                        throw new IOException("the answer is too long");
                    }
                }
            }
            return all.toString(StandardCharsets.UTF_8);
        } finally {
            c.disconnect();
        }
    }
}
