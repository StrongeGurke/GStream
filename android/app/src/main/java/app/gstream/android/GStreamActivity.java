package app.gstream.android;

import android.app.ActivityManager;
import android.app.NativeActivity;
import android.app.PictureInPictureParams;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ActivityInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.PixelFormat;
import android.graphics.pdf.PdfRenderer;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.provider.Settings;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.text.InputType;
import android.util.Base64;
import android.util.Rational;
import android.view.KeyEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.FrameLayout;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.security.cert.Certificate;
import java.security.cert.X509Certificate;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Locale;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * The window of GStream. The interface is drawn by the Rust library into the window itself; this
 * class adds what only Java reaches, see crates/app/src/android.rs.
 */
public final class GStreamActivity extends NativeActivity {
    static {
        // Also loaded by NativeActivity, but the native methods below are only found this way.
        System.loadLibrary("gstream");
    }

    private static final int PICK = 1;
    private static final String KEY = "gstream";

    private SurfaceView video;
    private TextTarget keys;
    /** Whether the interface wants the soft keyboard, and whether it is there. */
    private boolean typing;
    private boolean keyboard;

    private native void nativeText(String text);

    private native void nativeDelete(int count);

    private native void nativeKey(int code);

    private native void nativeKeyboardDismissed();

    private native void nativeInsets(int left, int top, int right, int bottom);

    private native void nativeSurface(Surface surface);

    private native void nativeSurfaceSize(int width, int height);

    private native void nativeStopped();

    private native void nativeLeftPip();

    private native void nativePicked(String path);

    @Override
    protected void onCreate(Bundle state) {
        Window window = getWindow();
        // The video's surface lies below the window and shows where nothing is drawn.
        window.setFormat(PixelFormat.TRANSLUCENT);
        super.onCreate(state);
        window.setStatusBarColor(Color.TRANSPARENT);
        window.setNavigationBarColor(Color.BLACK);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams p = window.getAttributes();
            p.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            window.setAttributes(p);
        }
        edgeToEdge();

        FrameLayout layer = new FrameLayout(this);
        video = new SurfaceView(this);
        video.getHolder().addCallback(new VideoSurface());
        layer.addView(video, new FrameLayout.LayoutParams(1, 1));
        keys = new TextTarget(this);
        layer.addView(keys, new FrameLayout.LayoutParams(1, 1));
        addContentView(layer, new FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT));

        window.getDecorView().setOnApplyWindowInsetsListener((view, insets) -> {
            report(insets);
            return view.onApplyWindowInsets(insets);
        });
    }

    @SuppressWarnings("deprecation")
    private void edgeToEdge() {
        if (Build.VERSION.SDK_INT >= 30) {
            getWindow().setDecorFitsSystemWindows(false);
        } else {
            getWindow().getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                    | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                    | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        }
    }

    @SuppressWarnings("deprecation")
    private void report(WindowInsets insets) {
        if (Build.VERSION.SDK_INT >= 30) {
            Insets bars = insets.getInsets(
                    WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            Insets ime = insets.getInsets(WindowInsets.Type.ime());
            nativeInsets(bars.left, bars.top, bars.right, Math.max(bars.bottom, ime.bottom));
            keyboardIs(insets.isVisible(WindowInsets.Type.ime()));
        } else {
            keyboardIs(insets.getSystemWindowInsetBottom() > insets.getStableInsetBottom());
            nativeInsets(insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
        }
    }

    private void keyboardIs(boolean shown) {
        if (keyboard && !shown && typing) {
            typing = false;
            nativeKeyboardDismissed();
        }
        keyboard = shown;
    }

    /**
     * Hands the video's surface to the player. Never the activity itself: NativeActivity gets the
     * window everything is drawn into through methods of the same names, and without them the
     * library waits for a window forever.
     */
    private final class VideoSurface implements SurfaceHolder.Callback {
        @Override
        public void surfaceCreated(SurfaceHolder holder) {
            nativeSurface(holder.getSurface());
        }

        @Override
        public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            nativeSurfaceSize(width, height);
        }

        @Override
        public void surfaceDestroyed(SurfaceHolder holder) {
            nativeSurface(null);
        }
    }

    /**
     * Ends the process with the activity. NativeActivity would wait here for the library, whose event
     * loop never ends by itself, and a second activity can't start another loop in the same process.
     */
    @Override
    protected void onDestroy() {
        android.os.Process.killProcess(android.os.Process.myPid());
        super.onDestroy();
    }

    @Override
    protected void onStop() {
        super.onStop();
        nativeStopped();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean in, Configuration config) {
        super.onPictureInPictureModeChanged(in, config);
        if (!in) {
            nativeLeftPip();
        }
    }

    // --- Called by the library, on its own thread ---

    public void videoPlace(int x, int y, int width, int height) {
        runOnUiThread(() -> {
            FrameLayout.LayoutParams p = new FrameLayout.LayoutParams(width, height);
            p.leftMargin = x;
            p.topMargin = y;
            video.setLayoutParams(p);
        });
    }

    /** Hidden video is parked outside the window: the surface and the player stay alive. */
    public void videoVisible(boolean on) {
        runOnUiThread(() -> video.setTranslationX(on ? 0 : 100_000));
    }

    public void showKeyboard(boolean on) {
        runOnUiThread(() -> {
            InputMethodManager m = getSystemService(InputMethodManager.class);
            typing = on;
            // Only while somebody types: Android focuses what it can by itself, and then opens the
            // keyboard for it.
            keys.setFocusable(on);
            keys.setFocusableInTouchMode(on);
            if (on) {
                keys.requestFocus();
                m.showSoftInput(keys, 0);
            } else {
                m.hideSoftInputFromWindow(keys.getWindowToken(), 0);
                keys.clearFocus();
            }
        });
    }

    /** Back on the first page: the app stays as it is, behind the home screen. */
    public void leave() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    public void keepScreenOn(boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    public void setSecure(boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
            }
        });
    }

    /** Full screen is for video: without the bars, and sideways. */
    @SuppressWarnings("deprecation")
    public void setFullscreen(boolean on) {
        runOnUiThread(() -> {
            setRequestedOrientation(on
                    ? ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                    : ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED);
            if (Build.VERSION.SDK_INT >= 30) {
                WindowInsetsController c = getWindow().getInsetsController();
                if (c != null) {
                    c.setSystemBarsBehavior(
                            WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
                    if (on) {
                        c.hide(WindowInsets.Type.systemBars());
                    } else {
                        c.show(WindowInsets.Type.systemBars());
                    }
                }
            } else {
                View decor = getWindow().getDecorView();
                decor.setSystemUiVisibility(on
                        ? View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY
                        | View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        : View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
            }
        });
    }

    public boolean enterPip() {
        if (!getPackageManager().hasSystemFeature(PackageManager.FEATURE_PICTURE_IN_PICTURE)) {
            return false;
        }
        runOnUiThread(() -> enterPictureInPictureMode(new PictureInPictureParams.Builder()
                .setAspectRatio(new Rational(16, 9))
                .build()));
        return true;
    }

    public boolean setClipboard(String text) {
        runOnUiThread(() -> getSystemService(ClipboardManager.class)
                .setPrimaryClip(ClipData.newPlainText("GStream", text)));
        return true;
    }

    /** One line per fact, in the order `android.rs` reads them. */
    public String deviceInfo() {
        ActivityManager.MemoryInfo memory = new ActivityManager.MemoryInfo();
        getSystemService(ActivityManager.class).getMemoryInfo(memory);
        String processor = Build.VERSION.SDK_INT >= 31 ? Build.SOC_MODEL : Build.HARDWARE;
        float animations = Settings.Global.getFloat(
                getContentResolver(), Settings.Global.ANIMATOR_DURATION_SCALE, 1f);
        BatteryManager battery = getSystemService(BatteryManager.class);
        return String.join("\n",
                Locale.getDefault().toLanguageTag(),
                processor,
                Long.toString(memory.totalMem),
                battery.isCharging() ? "0" : "1",
                "Android " + Build.VERSION.RELEASE + " (API " + Build.VERSION.SDK_INT + ")",
                Build.MODEL,
                Float.toString(getResources().getConfiguration().fontScale),
                animations == 0f ? "0" : "1");
    }

    /** `name=hd` or `name=4k` for every format a hardware decoder takes. */
    public String codecs() {
        String[][] wanted = {
            {"H.264", "video/avc"}, {"HEVC", "video/hevc"}, {"HEVC 10-bit", "video/hevc"},
            {"VP9", "video/x-vnd.on2.vp9"}, {"VP9 10-bit", "video/x-vnd.on2.vp9"},
            {"AV1", "video/av01"}, {"AV1 10-bit", "video/av01"}, {"MPEG-2", "video/mpeg2"},
        };
        StringBuilder out = new StringBuilder();
        MediaCodecInfo[] all = new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos();
        for (String[] format : wanted) {
            boolean found = false;
            boolean large = false;
            for (MediaCodecInfo codec : all) {
                if (codec.isEncoder() || !hardware(codec)) {
                    continue;
                }
                for (String type : codec.getSupportedTypes()) {
                    if (!type.equalsIgnoreCase(format[1])) {
                        continue;
                    }
                    MediaCodecInfo.CodecCapabilities c = codec.getCapabilitiesForType(type);
                    if (format[0].endsWith("10-bit") && !tenBit(format[1], c)) {
                        continue;
                    }
                    found = true;
                    large |= c.getVideoCapabilities().isSizeSupported(3840, 2160);
                }
            }
            if (found) {
                out.append(format[0]).append(large ? "=4k\n" : "=hd\n");
            }
        }
        return out.toString();
    }

    private static boolean hardware(MediaCodecInfo codec) {
        if (Build.VERSION.SDK_INT >= 29) {
            return codec.isHardwareAccelerated();
        }
        String name = codec.getName().toLowerCase(Locale.ROOT);
        return !name.startsWith("omx.google.") && !name.startsWith("c2.android.");
    }

    private static boolean tenBit(String type, MediaCodecInfo.CodecCapabilities c) {
        for (MediaCodecInfo.CodecProfileLevel p : c.profileLevels) {
            if (type.equals("video/hevc")
                    && p.profile == MediaCodecInfo.CodecProfileLevel.HEVCProfileMain10) {
                return true;
            }
            if (type.equals("video/x-vnd.on2.vp9")
                    && p.profile == MediaCodecInfo.CodecProfileLevel.VP9Profile2) {
                return true;
            }
            if (type.equals("video/av01")
                    && p.profile == MediaCodecInfo.CodecProfileLevel.AV1ProfileMain10) {
                return true;
            }
        }
        return false;
    }

    /** Writes the trusted certificate authorities as PEM and returns them as DER. */
    public byte[][] certificates(String path) throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidCAStore");
        store.load(null);
        ArrayList<byte[]> out = new ArrayList<>();
        // The player may read the list of the last start meanwhile, so it is replaced as a whole.
        File fresh = new File(path + ".new");
        try (OutputStream pem = new FileOutputStream(fresh)) {
            for (String alias : Collections.list(store.aliases())) {
                Certificate c = store.getCertificate(alias);
                if (!(c instanceof X509Certificate)) {
                    continue;
                }
                byte[] der = c.getEncoded();
                out.add(der);
                String text = "-----BEGIN CERTIFICATE-----\n"
                        + Base64.encodeToString(der, Base64.DEFAULT)
                        + "-----END CERTIFICATE-----\n";
                pem.write(text.getBytes(StandardCharsets.US_ASCII));
            }
        }
        if (!fresh.renameTo(new File(path))) {
            throw new java.io.IOException("the list of authorities couldn't be written");
        }
        return out.toArray(new byte[0][]);
    }

    // --- Access tokens: AES-GCM with a key that stays inside the Android Keystore ---

    private SharedPreferences secrets() {
        return getSharedPreferences("secrets", Context.MODE_PRIVATE);
    }

    private static SecretKey key() throws Exception {
        KeyStore store = KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (store.containsAlias(KEY)) {
            return (SecretKey) store.getKey(KEY, null);
        }
        KeyGenerator generator =
                KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        generator.init(new KeyGenParameterSpec.Builder(
                KEY, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build());
        return generator.generateKey();
    }

    public boolean secretStore(String account, String secret) {
        try {
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, key());
            // The account is bound to the value, so that entries can't be swapped.
            cipher.updateAAD(account.getBytes(StandardCharsets.UTF_8));
            byte[] sealed = cipher.doFinal(secret.getBytes(StandardCharsets.UTF_8));
            String value = Base64.encodeToString(cipher.getIV(), Base64.NO_WRAP) + ":"
                    + Base64.encodeToString(sealed, Base64.NO_WRAP);
            return secrets().edit().putString(account, value).commit();
        } catch (Exception e) {
            return false;
        }
    }

    public String secretLoad(String account) {
        String value = secrets().getString(account, null);
        if (value == null) {
            return null;
        }
        try {
            String[] parts = value.split(":");
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, key(),
                    new GCMParameterSpec(128, Base64.decode(parts[0], Base64.NO_WRAP)));
            cipher.updateAAD(account.getBytes(StandardCharsets.UTF_8));
            byte[] open = cipher.doFinal(Base64.decode(parts[1], Base64.NO_WRAP));
            return new String(open, StandardCharsets.UTF_8);
        } catch (Exception e) {
            return null;
        }
    }

    public boolean secretDelete(String account) {
        return secrets().edit().remove(account).commit();
    }

    public boolean secretClear() {
        return secrets().edit().clear().commit();
    }

    // --- Files ---

    public boolean pickFile(String mime) {
        Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT)
                .addCategory(Intent.CATEGORY_OPENABLE)
                .setType(mime);
        runOnUiThread(() -> {
            try {
                startActivityForResult(intent, PICK);
            } catch (Exception e) {
                nativePicked(null);
            }
        });
        return true;
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK) {
            return;
        }
        Uri uri = result == RESULT_OK && data != null ? data.getData() : null;
        if (uri == null) {
            nativePicked(null);
            return;
        }
        new Thread(() -> nativePicked(copy(uri))).start();
    }

    private String copy(Uri uri) {
        File to = new File(getCacheDir(), "picked");
        try (InputStream in = getContentResolver().openInputStream(uri);
                OutputStream out = new FileOutputStream(to)) {
            byte[] buffer = new byte[65536];
            long total = 0;
            for (int n; (n = in.read(buffer)) > 0; ) {
                total += n;
                // Pictures and pet packs are far smaller.
                if (total > 64L << 20) {
                    return null;
                }
                out.write(buffer, 0, n);
            }
            return to.getAbsolutePath();
        } catch (Exception e) {
            return null;
        }
    }

    /** `pages width height` of the first page, or null if it can't be opened. */
    public String pdfInfo(String path) {
        try (ParcelFileDescriptor file = ParcelFileDescriptor.open(
                new File(path), ParcelFileDescriptor.MODE_READ_ONLY);
                PdfRenderer pdf = new PdfRenderer(file);
                PdfRenderer.Page page = pdf.openPage(0)) {
            return pdf.getPageCount() + " " + page.getWidth() + " " + page.getHeight();
        } catch (Exception e) {
            return null;
        }
    }

    public byte[] pdfPage(String path, Integer number, Integer width) {
        try (ParcelFileDescriptor file = ParcelFileDescriptor.open(
                new File(path), ParcelFileDescriptor.MODE_READ_ONLY);
                PdfRenderer pdf = new PdfRenderer(file);
                PdfRenderer.Page page = pdf.openPage(number)) {
            float tall = page.getHeight() / (float) Math.max(1, page.getWidth());
            // Extremely tall pages stay within what a texture can hold.
            int w = (int) Math.max(1, Math.min(width, 4000 / Math.max(1f, tall)));
            int h = (int) Math.max(1, w * tall);
            Bitmap bitmap = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
            bitmap.eraseColor(Color.WHITE);
            page.render(bitmap, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY);
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
            bitmap.recycle();
            return out.toByteArray();
        } catch (Exception e) {
            return null;
        }
    }

    /**
     * What the soft keyboard types into. It holds no text: everything goes on to the fields of the
     * interface.
     */
    private final class TextTarget extends View {
        TextTarget(Context context) {
            super(context);
            setFocusable(false);
        }

        @Override
        public boolean onCheckIsTextEditor() {
            return true;
        }

        @Override
        public InputConnection onCreateInputConnection(EditorInfo info) {
            // Without suggestions and learning: addresses, names and passwords are typed here.
            info.inputType = InputType.TYPE_CLASS_TEXT
                    | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
                    | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS;
            info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                    | EditorInfo.IME_ACTION_DONE;
            return new BaseInputConnection(this, false) {
                private int composed;

                @Override
                public boolean commitText(CharSequence text, int cursor) {
                    replace(text);
                    composed = 0;
                    return true;
                }

                @Override
                public boolean setComposingText(CharSequence text, int cursor) {
                    replace(text);
                    composed = Character.codePointCount(text, 0, text.length());
                    return true;
                }

                @Override
                public boolean finishComposingText() {
                    composed = 0;
                    return true;
                }

                private void replace(CharSequence text) {
                    if (composed > 0) {
                        nativeDelete(composed);
                    }
                    if (text.length() > 0) {
                        nativeText(text.toString());
                    }
                }

                @Override
                public boolean deleteSurroundingText(int before, int after) {
                    nativeDelete(before);
                    return true;
                }

                @Override
                public boolean performEditorAction(int action) {
                    nativeKey(1);
                    return true;
                }

                @Override
                public boolean sendKeyEvent(KeyEvent event) {
                    if (event.getAction() != KeyEvent.ACTION_DOWN) {
                        return true;
                    }
                    if (event.getKeyCode() == KeyEvent.KEYCODE_DEL) {
                        nativeKey(2);
                    } else if (event.getKeyCode() == KeyEvent.KEYCODE_ENTER) {
                        nativeKey(1);
                    } else if (event.getUnicodeChar() > 0) {
                        nativeText(new String(Character.toChars(event.getUnicodeChar())));
                    }
                    return true;
                }
            };
        }
    }
}
