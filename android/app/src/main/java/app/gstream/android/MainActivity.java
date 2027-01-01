package app.gstream.android;

import android.app.ActivityManager;
import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.pdf.PdfRenderer;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.os.PowerManager;
import android.os.Process;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.text.InputType;
import android.util.Base64;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsAnimation;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.window.BackEvent;
import android.window.OnBackAnimationCallback;
import android.window.OnBackInvokedCallback;
import android.window.OnBackInvokedDispatcher;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.security.cert.Certificate;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * egui's NativeActivity, with only what Rust can't do by itself: text from the soft keyboard,
 * the insets of the system bars, calls that need the UI thread, the Keystore and a few system
 * services. Everything else is in the Rust library, which starts in {@code android_main}.
 */
public final class MainActivity extends NativeActivity {
    static {
        // Also loaded by NativeActivity; this makes the native methods below known to Java.
        System.loadLibrary("gstream");
    }

    private static final int KEY_BACKSPACE = 0;
    private static final int KEY_ENTER = 1;
    private static final int KEY_DELETE = 2;
    private static final int PICK = 1;
    private static final int BACK_STARTED = 0;
    private static final int BACK_MOVED = 1;
    private static final int BACK_CANCELLED = 2;
    private static final int BACK_INVOKED = 3;

    /** The registered callback of the back gesture, from Android 13 on. */
    private Object back;

    private InputView input;
    /** Made when something first plays. */
    private NowPlaying nowPlaying;

    private static native void onText(String text);
    private static native void onKey(int key);
    private static native void onInsets(int left, int top, int right, int bottom);
    private static native void onLeft();
    private static native void onPicked(String path);
    private static native void onBack(int phase, float progress, boolean left);
    static native void onMedia(int what, long position);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().setStatusBarColor(Color.TRANSPARENT);
        getWindow().setNavigationBarColor(Color.TRANSPARENT);
        input = new InputView(this);
        addContentView(input, new ViewGroup.LayoutParams(1, 1));
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            // While the keyboard moves, its frames are reported below: this already has the end.
            if (!keyboardMoves) {
                report(insets);
            }
            return view.onApplyWindowInsets(insets);
        });
        if (Build.VERSION.SDK_INT >= 30) {
            followKeyboard(decor);
        }
    }

    private boolean keyboardMoves;

    /** Reports every frame of the keyboard's way, so that the search field rides on it. */
    private void followKeyboard(View decor) {
        decor.setWindowInsetsAnimationCallback(new WindowInsetsAnimation.Callback(
                WindowInsetsAnimation.Callback.DISPATCH_MODE_CONTINUE_ON_SUBTREE) {
            @Override
            public void onPrepare(WindowInsetsAnimation animation) {
                if ((animation.getTypeMask() & WindowInsets.Type.ime()) != 0) {
                    keyboardMoves = true;
                }
            }

            @Override
            public WindowInsets onProgress(WindowInsets insets,
                    java.util.List<WindowInsetsAnimation> running) {
                report(insets);
                return insets;
            }

            @Override
            public void onEnd(WindowInsetsAnimation animation) {
                if ((animation.getTypeMask() & WindowInsets.Type.ime()) != 0) {
                    keyboardMoves = false;
                    decor.requestApplyInsets();
                }
            }
        });
    }

    /**
     * winit never ends its loop for an activity that goes, and NativeActivity would wait for it
     * on the UI thread for ever. The process ends instead; Android starts a fresh one when the
     * app is wanted again.
     */
    @Override
    protected void onDestroy() {
        Process.killProcess(Process.myPid());
    }

    @Override
    protected void onStop() {
        super.onStop();
        onLeft();
    }

    @SuppressWarnings("deprecation")
    private static void report(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            Insets i = insets.getInsets(WindowInsets.Type.systemBars()
                    | WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
            onInsets(i.left, i.top, i.right, i.bottom);
        } else {
            onInsets(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        }
    }

    /**
     * The one view the keyboard writes into. An editor only while the app waits for text, or
     * Android would open the keyboard by itself whenever the window gets the focus.
     */
    private static final class InputView extends View {
        private boolean typing;

        InputView(Context context) {
            super(context);
        }

        void setTyping(boolean on) {
            typing = on;
            setFocusable(on);
            setFocusableInTouchMode(on);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return typing;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo out) {
            // Visible password: keyboards neither learn what is typed nor compose words.
            out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                    | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            out.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI | EditorInfo.IME_FLAG_NO_FULLSCREEN
                    | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING | EditorInfo.IME_ACTION_DONE;
            return new BaseInputConnection(this, false) {
                private CharSequence composing = "";

                @Override
                public boolean commitText(CharSequence text, int cursor) {
                    composing = "";
                    send(text);
                    return true;
                }

                @Override
                public boolean setComposingText(CharSequence text, int cursor) {
                    composing = text.toString();
                    return true;
                }

                @Override
                public boolean finishComposingText() {
                    send(composing);
                    composing = "";
                    return true;
                }

                @Override
                public boolean deleteSurroundingText(int before, int after) {
                    for (int i = 0; i < Math.min(before, 100); i++) {
                        onKey(KEY_BACKSPACE);
                    }
                    for (int i = 0; i < Math.min(after, 100); i++) {
                        onKey(KEY_DELETE);
                    }
                    return true;
                }

                @Override
                public boolean sendKeyEvent(KeyEvent event) {
                    if (event.getAction() == KeyEvent.ACTION_DOWN) {
                        int code = event.getKeyCode();
                        if (code == KeyEvent.KEYCODE_DEL) {
                            onKey(KEY_BACKSPACE);
                        } else if (code == KeyEvent.KEYCODE_FORWARD_DEL) {
                            onKey(KEY_DELETE);
                        } else if (code == KeyEvent.KEYCODE_ENTER) {
                            onKey(KEY_ENTER);
                        } else if (event.getUnicodeChar() != 0) {
                            send(new String(Character.toChars(event.getUnicodeChar())));
                        }
                    }
                    return true;
                }

                @Override
                public boolean performEditorAction(int action) {
                    onKey(KEY_ENTER);
                    return true;
                }

                private void send(CharSequence text) {
                    if (text.length() > 0) {
                        onText(text.toString());
                    }
                }
            };
        }
    }

    // --- Called from Rust, on its own threads ---

    public void setKeyboard(boolean show) {
        runOnUiThread(() -> {
            InputMethodManager keyboards = getSystemService(InputMethodManager.class);
            if (show) {
                input.setTyping(true);
                input.requestFocus();
                keyboards.restartInput(input);
                keyboards.showSoftInput(input, 0);
            } else {
                keyboards.hideSoftInputFromWindow(input.getWindowToken(), 0);
                input.clearFocus();
                input.setTyping(false);
            }
        });
    }

    @SuppressWarnings("deprecation")
    public void setFullscreen(boolean on) {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController c = getWindow().getInsetsController();
                if (c == null) {
                    return;
                }
                if (on) {
                    c.setSystemBarsBehavior(
                            WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    c.hide(WindowInsets.Type.systemBars());
                } else {
                    c.show(WindowInsets.Type.systemBars());
                }
            } else {
                int flags = on ? View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY : 0;
                getWindow().getDecorView().setSystemUiVisibility(flags);
            }
        });
    }

    public void setKeepScreenOn(boolean on) {
        setFlag(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON, on);
    }

    /** No screenshots, recordings or preview in the list of recent apps. */
    public void setSecure(boolean on) {
        setFlag(WindowManager.LayoutParams.FLAG_SECURE, on);
    }

    private void setFlag(int flag, boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(flag);
            } else {
                getWindow().clearFlags(flag);
            }
        });
    }

    /**
     * Whether GStream takes the back gesture: only while it has something to close. Before
     * Android 13 back comes as a key, which winit passes on.
     */
    public void setBack(boolean on) {
        if (Build.VERSION.SDK_INT >= 33) {
            runOnUiThread(() -> {
                OnBackInvokedDispatcher dispatcher = getOnBackInvokedDispatcher();
                if (on && back == null) {
                    back = Build.VERSION.SDK_INT >= 34 ? new Followed()
                            : (OnBackInvokedCallback) () -> onBack(BACK_INVOKED, 1f, true);
                    dispatcher.registerOnBackInvokedCallback(
                            OnBackInvokedDispatcher.PRIORITY_DEFAULT, (OnBackInvokedCallback) back);
                } else if (!on && back != null) {
                    dispatcher.unregisterOnBackInvokedCallback((OnBackInvokedCallback) back);
                    back = null;
                }
            });
        }
    }

    /** Android 14 says how far the gesture is, so that the page can follow the finger. */
    private static final class Followed implements OnBackAnimationCallback {
        @Override
        public void onBackStarted(BackEvent event) {
            onBack(BACK_STARTED, event.getProgress(), event.getSwipeEdge() == BackEvent.EDGE_LEFT);
        }

        @Override
        public void onBackProgressed(BackEvent event) {
            onBack(BACK_MOVED, event.getProgress(), event.getSwipeEdge() == BackEvent.EDGE_LEFT);
        }

        @Override
        public void onBackCancelled() {
            onBack(BACK_CANCELLED, 0f, true);
        }

        @Override
        public void onBackInvoked() {
            onBack(BACK_INVOKED, 1f, true);
        }
    }

    /** Back with nothing left to close: to the previous app, without ending this one. */
    public void leave() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    public void openUrl(String url) {
        runOnUiThread(() -> {
            try {
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
            } catch (RuntimeException e) {
                android.util.Log.w("GStream", "no app opens this address");
            }
        });
    }

    public void copy(String text) {
        runOnUiThread(() -> getSystemService(ClipboardManager.class)
                .setPrimaryClip(ClipData.newPlainText("GStream", text)));
    }

    // What plays, for the system. All of it on the UI thread.

    private void playing(java.util.function.Consumer<NowPlaying> what) {
        runOnUiThread(() -> {
            if (nowPlaying == null) {
                nowPlaying = new NowPlaying(this);
            }
            what.accept(nowPlaying);
        });
    }

    public void mediaShow(String item, String title, String artist, String album, long duration,
            boolean music) {
        playing(p -> p.show(item, title, artist, album, duration, music));
    }

    public void mediaArt(String item, byte[] picture) {
        playing(p -> p.art(item, picture));
    }

    public void mediaState(boolean playing, long position) {
        playing(p -> p.state(playing, position));
    }

    public void mediaStop() {
        runOnUiThread(() -> {
            if (nowPlaying != null) {
                nowPlaying.stop();
            }
        });
    }

    /** One line per fact, in the order droid.rs reads them. */
    public String facts() {
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        getSystemService(ActivityManager.class).getMemoryInfo(memory);
        BatteryManager battery = getSystemService(BatteryManager.class);
        float animations = Settings.Global.getFloat(getContentResolver(),
                Settings.Global.ANIMATOR_DURATION_SCALE, 1f);
        String processor = Build.VERSION.SDK_INT >= 31 ? Build.SOC_MODEL : Build.HARDWARE;
        return String.join("\n",
                Locale.getDefault().toLanguageTag(),
                processor,
                Long.toString(memory.totalMem),
                Boolean.toString(battery != null && !battery.isCharging()),
                "Android " + Build.VERSION.RELEASE + " (API " + Build.VERSION.SDK_INT + ")",
                Build.MANUFACTURER + " " + Build.MODEL,
                Float.toString(getResources().getConfiguration().fontScale),
                Boolean.toString(animations != 0f));
    }

    /** "saver", "warm" or nothing: whether the system asks to hold back right now. */
    public String heldBack() {
        PowerManager power = getSystemService(PowerManager.class);
        if (power.isPowerSaveMode()) {
            return "saver";
        }
        if (Build.VERSION.SDK_INT >= 29
                && power.getCurrentThermalStatus() >= PowerManager.THERMAL_STATUS_MODERATE) {
            return "warm";
        }
        return "";
    }

    public String folder(String kind) {
        if (kind.equals("files")) {
            return getFilesDir().getAbsolutePath();
        }
        File dir = getExternalFilesDir(kind);
        return dir == null ? null : dir.getAbsolutePath();
    }

    /** The certificate authorities the user trusts, as one PEM file. Returns its path. */
    public String certificates() {
        try {
            KeyStore store = KeyStore.getInstance("AndroidCAStore");
            store.load(null);
            File file = new File(getCacheDir(), "authorities.pem");
            try (OutputStream out = new FileOutputStream(file)) {
                for (String alias : Collections.list(store.aliases())) {
                    Certificate certificate = store.getCertificate(alias);
                    if (certificate == null) {
                        continue;
                    }
                    out.write("-----BEGIN CERTIFICATE-----\n".getBytes(StandardCharsets.US_ASCII));
                    out.write(Base64.encode(certificate.getEncoded(), Base64.DEFAULT));
                    out.write("-----END CERTIFICATE-----\n".getBytes(StandardCharsets.US_ASCII));
                }
            }
            return file.getAbsolutePath();
        } catch (Exception e) {
            android.util.Log.w("GStream", "the system's certificates couldn't be read", e);
            return null;
        }
    }

    /** Video formats a hardware decoder takes: "h264 uhd" per line. */
    public String decoders() {
        Map<String, String> wanted = new LinkedHashMap<>();
        wanted.put("video/avc", "H.264");
        wanted.put("video/hevc", "HEVC");
        wanted.put("video/x-vnd.on2.vp9", "VP9");
        wanted.put("video/av01", "AV1");
        wanted.put("video/mpeg2", "MPEG-2");
        Map<String, Boolean> found = new HashMap<>();
        for (MediaCodecInfo codec : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (codec.isEncoder() || isSoftware(codec)) {
                continue;
            }
            for (String type : codec.getSupportedTypes()) {
                String name = wanted.get(type.toLowerCase(Locale.ROOT));
                if (name == null) {
                    continue;
                }
                MediaCodecInfo.VideoCapabilities video =
                        codec.getCapabilitiesForType(type).getVideoCapabilities();
                boolean uhd = video != null && video.isSizeSupported(3840, 2160);
                found.put(name, uhd || Boolean.TRUE.equals(found.get(name)));
            }
        }
        StringBuilder out = new StringBuilder();
        for (String name : wanted.values()) {
            Boolean uhd = found.get(name);
            if (uhd != null) {
                out.append(name).append(uhd ? " uhd\n" : " hd\n");
            }
        }
        return out.toString();
    }

    private static boolean isSoftware(MediaCodecInfo codec) {
        if (Build.VERSION.SDK_INT >= 29) {
            return !codec.isHardwareAccelerated();
        }
        String name = codec.getName().toLowerCase(Locale.ROOT);
        return name.startsWith("omx.google.") || name.startsWith("c2.android.");
    }

    // Access tokens, encrypted with a key that never leaves the Android Keystore.

    private SharedPreferences secrets() {
        return getSharedPreferences("secrets", MODE_PRIVATE);
    }

    private static SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias("gstream")) {
            return (SecretKey) store.getKey("gstream", null);
        }
        KeyGenerator generator =
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder("gstream",
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build());
        return generator.generateKey();
    }

    public boolean secretStore(String account, String secret) {
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, key());
            // The account is bound to its token, so that entries can't be swapped.
            cipher.updateAAD(account.getBytes(StandardCharsets.UTF_8));
            byte[] sealed = cipher.doFinal(secret.getBytes(StandardCharsets.UTF_8));
            String value = Base64.encodeToString(cipher.getIV(), Base64.NO_WRAP) + ":"
                    + Base64.encodeToString(sealed, Base64.NO_WRAP);
            return secrets().edit().putString(account, value).commit();
        } catch (Exception e) {
            android.util.Log.w("GStream", "the Keystore refused a token", e);
            return false;
        }
    }

    public String secretLoad(String account) {
        String value = secrets().getString(account, null);
        if (value == null) {
            return null;
        }
        try {
            String[] parts = value.split(":", 2);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, key(),
                    new GCMParameterSpec(128, Base64.decode(parts[0], Base64.NO_WRAP)));
            cipher.updateAAD(account.getBytes(StandardCharsets.UTF_8));
            return new String(cipher.doFinal(Base64.decode(parts[1], Base64.NO_WRAP)),
                    StandardCharsets.UTF_8);
        } catch (Exception e) {
            android.util.Log.w("GStream", "a stored token couldn't be read", e);
            return null;
        }
    }

    public void secretDelete(String account) {
        secrets().edit().remove(account).commit();
    }

    public void secretClear() {
        secrets().edit().clear().commit();
    }

    // PDF pages, drawn by the system.

    private final Map<Integer, PdfRenderer> documents = new HashMap<>();
    private int nextDocument = 1;

    /** "id pages aspect" of the file, or null if it can't be opened. */
    public synchronized String pdfOpen(String path) {
        try {
            PdfRenderer renderer = new PdfRenderer(ParcelFileDescriptor.open(new File(path),
                    ParcelFileDescriptor.MODE_READ_ONLY));
            float aspect = 1f;
            if (renderer.getPageCount() > 0) {
                try (PdfRenderer.Page page = renderer.openPage(0)) {
                    aspect = (float) page.getWidth() / Math.max(1, page.getHeight());
                }
            }
            int id = nextDocument++;
            documents.put(id, renderer);
            return id + " " + renderer.getPageCount() + " " + aspect;
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    public synchronized byte[] pdfPage(int id, int number, int width) {
        PdfRenderer renderer = documents.get(id);
        if (renderer == null || number >= renderer.getPageCount()) {
            return null;
        }
        try (PdfRenderer.Page page = renderer.openPage(number)) {
            int height = Math.max(1, Math.round((float) width * page.getHeight() / page.getWidth()));
            Bitmap bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888);
            bitmap.eraseColor(Color.WHITE);
            page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
            bitmap.recycle();
            return out.toByteArray();
        }
    }

    public synchronized void pdfClose(int id) {
        PdfRenderer renderer = documents.remove(id);
        if (renderer != null) {
            renderer.close();
        }
    }

    // Picking a file, through the system's picker: no storage permission.

    public void pickFile(String type) {
        runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                    .addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(type);
            try {
                startActivityForResult(intent, PICK);
            } catch (RuntimeException e) {
                onPicked("");
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        if (request != PICK) {
            return;
        }
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            onPicked("");
            return;
        }
        // Copied into the cache, as the code that reads it wants a file. Off the UI thread.
        new Thread(() -> onPicked(copyToCache(uri))).start();
    }

    private String copyToCache(Uri uri) {
        String name = "picked";
        try (Cursor c = getContentResolver().query(uri,
                new String[] {OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst() && c.getString(0) != null) {
                name = new File(c.getString(0)).getName();
            }
        }
        File file = new File(getCacheDir(), name);
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream out = new FileOutputStream(file)) {
            byte[] buffer = new byte[1 << 16];
            long left = 256L << 20;
            for (int n; (n = in.read(buffer)) > 0;) {
                left -= n;
                if (left < 0) {
                    return "";
                }
                out.write(buffer, 0, n);
            }
            return file.getAbsolutePath();
        } catch (IOException | RuntimeException e) {
            return "";
        }
    }
}
