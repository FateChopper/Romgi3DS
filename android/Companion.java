package dev.fatechopper.romgi;

import android.content.res.Configuration;
import android.hardware.display.DisplayManager;
import android.os.Bundle;
import android.view.Display;

/** Only Rust launches this private task, always on a specific display. */
public final class Companion extends android.app.NativeActivity {
    private int destination;
    private DisplayManager displays;

    // Android can move this task over the host while getDisplay() still
    // reports the old panel. Removal is authoritative even in that interval.
    private final DisplayManager.DisplayListener listener = new DisplayManager.DisplayListener() {
        @Override public void onDisplayRemoved(int id) {
            if (id == destination && displays != null && !isFinishing()) finish();
        }

        @Override public void onDisplayChanged(int id) {
            if (id == destination) checkDestination();
        }

        @Override public void onDisplayAdded(int id) {}
    };

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        destination = getIntent().getIntExtra("romgi.destination", -1);
        DisplayManager manager = getSystemService(DisplayManager.class);
        if (destination < 0 || manager == null) {
            finish();
            return;
        }
        // Keep listening while paused or stopped. Register on the UI thread
        // before checking for removal during launch.
        displays = manager;
        displays.registerDisplayListener(listener, null);
        checkDestination();
    }

    private void checkDestination() {
        if (displays == null || isFinishing()) return;
        Display current = getDisplay();
        if (displays.getDisplay(destination) == null
                || (current != null && current.getDisplayId() != destination)) {
            finish();
        }
    }

    @Override protected void onResume() {
        super.onResume();
        checkDestination();
    }

    @Override public void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        checkDestination();
    }

    @Override protected void onDestroy() {
        if (displays != null) {
            displays.unregisterDisplayListener(listener);
            displays = null;
        }
        super.onDestroy();
    }
}
