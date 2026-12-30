#!/usr/bin/env bash
# Compile the production Companion unchanged against a small JVM lifecycle fixture.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cp android/Companion.java "$work/"
cd "$work"
mkdir -p android/{app,content/res,hardware/display,os,view}
echo 'package android.os; public class Bundle {}' >android/os/Bundle.java
echo 'package android.os; public class Handler {}' >android/os/Handler.java
echo 'package android.content.res; public class Configuration {}' >android/content/res/Configuration.java
cat >android/view/Display.java <<'JAVA'
package android.view;
public class Display {
    private final int id;
    public Display(int id) { this.id = id; }
    public int getDisplayId() { return id; }
}
JAVA
cat >android/content/Intent.java <<'JAVA'
package android.content;
public class Intent {
    public int target;
    public int getIntExtra(String name, int fallback) {
        return "romgi.destination".equals(name) ? target : fallback;
    }
}
JAVA
cat >android/hardware/display/DisplayManager.java <<'JAVA'
package android.hardware.display;
import android.view.Display;
import java.util.*;
public class DisplayManager {
    public interface DisplayListener {
        void onDisplayAdded(int id);
        void onDisplayChanged(int id);
        void onDisplayRemoved(int id);
    }
    public final Set<Integer> ids = new HashSet<>(List.of(0, 5, 6));
    public final List<DisplayListener> listeners = new ArrayList<>();
    public Display getDisplay(int id) { return ids.contains(id) ? new Display(id) : null; }
    public void registerDisplayListener(DisplayListener listener, android.os.Handler handler) {
        listeners.add(listener);
    }
    public void unregisterDisplayListener(DisplayListener listener) {
        if (!listeners.remove(listener)) throw new AssertionError("Unexpected unregister");
    }
    public void remove(int id) {
        ids.remove(id);
        for (DisplayListener listener : List.copyOf(listeners)) listener.onDisplayRemoved(id);
    }
}
JAVA
cat >android/app/NativeActivity.java <<'JAVA'
package android.app;
import android.content.Intent;
import android.content.res.Configuration;
import android.hardware.display.DisplayManager;
import android.view.Display;
public class NativeActivity {
    private DisplayManager service;
    private final Intent intent = new Intent();
    public Display current;
    public int finishes, destroys;
    public Intent getIntent() { return intent; }
    public Display getDisplay() { return current; }
    public <T> T getSystemService(Class<T> type) { return type.cast(service); }
    public boolean isFinishing() { return finishes != 0; }
    public void finish() { finishes++; }
    protected void onCreate(android.os.Bundle state) {}
    protected void onResume() {}
    protected void onPause() {}
    protected void onStop() {}
    protected void onDestroy() { destroys++; }
    public void onConfigurationChanged(Configuration config) {}
    public void create(DisplayManager manager, int requested, int actual) {
        service = manager;
        intent.target = requested;
        current = new Display(actual);
        onCreate(null);
    }
    public void resume() { onResume(); }
    public void stop() { onPause(); onStop(); }
    public void destroy() { onDestroy(); }
}
JAVA
cat >CompanionTest.java <<'JAVA'
import android.app.NativeActivity;
import android.content.res.Configuration;
import android.hardware.display.DisplayManager;
import android.view.Display;
import dev.fatechopper.romgi.Companion;

public class CompanionTest {
    static void check(boolean ok, String detail) {
        if (!ok) throw new AssertionError(detail);
    }
    public static void main(String[] args) {
        DisplayManager manager = new DisplayManager();
        NativeActivity host = new NativeActivity(), independent = new NativeActivity();
        host.create(manager, -1, 0);
        independent.create(manager, -1, 6);
        for (boolean stopped : new boolean[]{false, true}) {
            manager.ids.add(5);
            Companion task = new Companion();
            task.create(manager, 5, 5);
            task.resume();
            if (stopped) task.stop();
            manager.remove(8);
            check(task.finishes == 0, "Unrelated removal");
            // Android moved the task above the host, but the Activity still
            // reports display 5 and there is no further renderer polling.
            manager.remove(5);
            check(task.finishes == 1, "Removed display 5 left the companion over the host");
            manager.remove(5);
            task.onConfigurationChanged(new Configuration());
            check(task.finishes == 1, "Duplicate finish");
            task.destroy();
            check(task.destroys == 1 && manager.listeners.isEmpty(), "Removal leaked listener");
        }
        check(host.finishes == 0 && independent.finishes == 0, "Other activity closed");

        // The host can start on a nonzero display and target display 0.
        Companion zero = new Companion();
        zero.create(manager, 0, 0);
        zero.current = null;
        zero.resume();
        check(zero.finishes == 0 && manager.listeners.size() == 1, "Lost valid display 0");
        var queued = manager.listeners.get(0);
        zero.destroy();
        queued.onDisplayRemoved(0);
        check(zero.finishes == 0 && manager.listeners.isEmpty(), "Stale listener");

        for (int target : new int[]{-1, 5, 6}) {
            Companion late = new Companion();
            late.create(manager, target, target == 5 ? 5 : 0);
            check(late.finishes == 1, "Missing, removed or misrouted launch");
            late.destroy();
        }
        for (int mode = 0; mode < 3; mode++) {
            Companion replacement = new Companion();
            replacement.create(manager, 6, 6);
            var listener = manager.listeners.get(0);
            listener.onDisplayAdded(5);
            listener.onDisplayChanged(6);
            listener.onDisplayRemoved(5);
            check(replacement.finishes == 0, "Old display event closed replacement");
            replacement.current = new Display(0);
            if (mode == 0) replacement.onConfigurationChanged(new Configuration());
            if (mode == 1) replacement.resume();
            if (mode == 2) listener.onDisplayChanged(6);
            check(replacement.finishes == 1, "Missed migration");
            replacement.destroy();
        }
        check(manager.listeners.isEmpty(), "Listener survived teardown");
        System.out.println("PASS Companion removal, stopped task, migration, relaunch, display 0 and cleanup");
    }
}
JAVA
java -m jdk.compiler/com.sun.tools.javac.Main -source 11 -target 11 -Xlint:-options -proc:none -d classes \
    Companion.java CompanionTest.java android/{app,content,content/res,hardware/display,os,view}/*.java
java -cp classes CompanionTest
