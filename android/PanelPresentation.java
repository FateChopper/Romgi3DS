package dev.fatechopper.romgi;

import android.app.Activity;
import android.app.Application.ActivityLifecycleCallbacks;
import android.app.Presentation;
import android.hardware.display.DisplayManager;
import android.os.Bundle;
import android.util.Log;
import android.view.Display;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.WindowManager;

/** UI-thread bridge for displays that can host a Presentation without a second task. */
public final class PanelPresentation extends Presentation
        implements SurfaceHolder.Callback, ActivityLifecycleCallbacks {
    private static PanelPresentation current;
    private final Activity owner;
    private final long token;
    private boolean attached;
    private boolean tracking;
    private float downX, downY;

    private static native void attach(long token, int displayId, Surface surface);
    private static native void detach(long token);
    private static native void gesture(long token, float x0, float y0, float x1, float y1,
                                       long downTimeMs);

    // Keep this size check in sync with Display::is_thor_panel in src/display.rs.
    // A public built-in panel may lack the presentation flag. Let Android
    // decide whether show() is allowed, then fall back to the companion task.
    static boolean canTryWindow(int flags, int width, int height) {
        if ((flags & Display.FLAG_PRIVATE) != 0) return false;
        return (flags & Display.FLAG_PRESENTATION) != 0
                || (width == 1240 && height == 1080)
                || (width == 1080 && height == 1240);
    }

    public static boolean open(Activity owner, int displayId, long token) {
        PanelPresentation panel = null;
        try {
            if (owner.isFinishing() || owner.isDestroyed()) return false;
            Display source = owner.getDisplay();
            Display target = owner.getSystemService(DisplayManager.class).getDisplay(displayId);
            if (source == null || source.getDisplayId() == displayId
                    || target == null || !target.isValid()) return false;
            int state = target.getState();
            if (state != Display.STATE_ON && state != Display.STATE_UNKNOWN) return false;
            Display.Mode mode = target.getMode();
            if (!canTryWindow(target.getFlags(), mode.getPhysicalWidth(), mode.getPhysicalHeight())) {
                return false;
            }

            // NativeActivity loads the entry point itself. Register the library with
            // the app class loader as well so the VM can resolve the JNI callbacks.
            System.loadLibrary("romgi");
            if (current != null) current.dismiss();
            panel = new PanelPresentation(owner, target, token);
            panel.show();
            return panel.isShowing();
        } catch (RuntimeException | LinkageError error) {
            // WindowManager can reject show() after Presentation.onStart() has
            // registered its display listener but before dismiss() can run.
            if (panel != null && panel == current) panel.onStop();
            Log.w("Romgi", "Presentation rejected on display " + displayId
                    + " (" + error.getClass().getSimpleName() + ")");
            return false;
        }
    }

    public static void close(Activity owner) {
        if (current != null && current.owner == owner) current.dismiss();
    }

    private PanelPresentation(Activity owner, Display target, long token) {
        super(owner, target, android.R.style.Theme_Material_NoActionBar_Fullscreen);
        this.owner = owner;
        this.token = token;
        // Keep controller input on the host. The lower surface still accepts touch.
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
        SurfaceView view = new SurfaceView(getContext());
        view.getHolder().addCallback(this);
        view.setOnTouchListener((v, event) -> {
            // Dropping just the obscured event would let a later clear up finish the press.
            if ((event.getFlags() & MotionEvent.FLAG_WINDOW_IS_OBSCURED) != 0) {
                tracking = false;
                return true;
            }
            switch (event.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    tracking = attached;
                    downX = event.getX();
                    downY = event.getY();
                    break;
                case MotionEvent.ACTION_UP:
                    if (tracking) {
                        gesture(token, downX, downY, event.getX(), event.getY(), event.getDownTime());
                    }
                    tracking = false;
                    break;
                case MotionEvent.ACTION_CANCEL:
                case MotionEvent.ACTION_POINTER_DOWN:
                    tracking = false;
                    break;
            }
            return true;
        });
        setContentView(view);
    }

    @Override protected void onStart() {
        super.onStart();
        current = this;
        owner.registerActivityLifecycleCallbacks(this);
    }

    @Override protected void onStop() {
        if (current == this) current = null;
        owner.unregisterActivityLifecycleCallbacks(this);
        releaseSurface();
        super.onStop();
    }

    @Override public void surfaceCreated(SurfaceHolder holder) {
        if (current == this && !attached) {
            attach(token, getDisplay().getDisplayId(), holder.getSurface());
            attached = true;
        }
    }

    @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        tracking = false;
    }

    @Override public void surfaceDestroyed(SurfaceHolder holder) {
        releaseSurface();
    }

    private void releaseSurface() {
        tracking = false;
        if (attached) {
            attached = false;
            // Rust must finish using the native window before surfaceDestroyed returns.
            detach(token);
        }
    }

    @Override public void onActivityStopped(Activity activity) { dismiss(); }
    @Override public void onActivityDestroyed(Activity activity) { dismiss(); }
    @Override public void onActivityCreated(Activity activity, Bundle state) {}
    @Override public void onActivityStarted(Activity activity) {}
    @Override public void onActivityResumed(Activity activity) {}
    @Override public void onActivityPaused(Activity activity) {}
    @Override public void onActivitySaveInstanceState(Activity activity, Bundle state) {}
}
