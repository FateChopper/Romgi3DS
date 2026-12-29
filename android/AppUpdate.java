package dev.fatechopper.romgi;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;

import java.io.File;
import java.io.FileInputStream;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** One updater for the whole process, independent of both NativeActivity lifetimes. */
public final class AppUpdate {
    private static final long INTERVAL = 12L * 60 * 60 * 1000;
    private static final ExecutorService WORK = Executors.newSingleThreadExecutor();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static String state = "idle|Check for updates";
    private static ReleaseFeed.Release offer;
    private static WeakReference<Activity> owner = new WeakReference<>(null);
    private static int installing = -1;
    private static long submitted;

    private AppUpdate() {}

    // Called by the Rust host. Polling is side-effect free. The background worker
    // receives only application context and a weak UI reference, never a JNI ref.
    public static String action(Activity host, int op) {
        if (op == 5) return selfTest(host);
        synchronized (AppUpdate.class) {
            if (op == 0 || state.startsWith("busy|")) return state;
            // Smoke tests use an x86_64 emulator. Never query a live feed for
            // this unsupported ABI, even on images with ARM translation.
            if (Build.SUPPORTED_ABIS.length == 0 || !"arm64-v8a".equals(Build.SUPPORTED_ABIS[0])) {
                return state = "error|ARM64 updates only";
            }
            Context context = host.getApplicationContext();
            if (installing >= 0) {
                // A missing vendor callback must not permanently disable checks.
                if (op != 2 || SystemClock.elapsedRealtime() - submitted < 300_000) return state;
                int stale = installing;
                installing = -1;
                WORK.execute(() -> abandon(context, stale));
            }
            if (op == 1 || op == 2) {
                // A new activity can inherit a completed check in this process.
                // Only an active operation may suppress the worker's timer check.
                if (op == 1 && !canRefresh(state)) return state;
                String previous = state;
                state = "busy|Checking GitHub…";
                WORK.execute(() -> check(context, op == 1, previous));
            } else if (offer != null && ((op == 3 && state.startsWith("ready|"))
                    || (op == 4 && state.startsWith("permission|")))) {
                ReleaseFeed.Release release = offer;
                owner = new WeakReference<>(host);
                state = op == 3 ? "busy|Downloading update…" : "busy|Verifying update…";
                WORK.execute(() -> prepare(context, release, op == 3));
            }
            return state;
        }
    }

    private static synchronized void report(String next) { state = next; }

    private static File staged(Context context) {
        return new File(context.getCacheDir(), "romgi-update.apk");
    }

    private static boolean canRefresh(String status) {
        return status.startsWith("idle|") || status.startsWith("current|")
                || status.startsWith("error|") || status.startsWith("ready|");
    }

    private static boolean due(long now, long last) {
        return last <= 0 || last > now || now - last >= INTERVAL;
    }

    private static void check(Context context, boolean automatic, String previous) {
        try {
            SharedPreferences prefs = context.getSharedPreferences("updates", Context.MODE_PRIVATE);
            long now = System.currentTimeMillis();
            long last = prefs.getLong("attempt", 0);
            if (automatic && !due(now, last)) {
                // Keep a recently discovered update actionable across a restart.
                report(previous.startsWith("idle|") ? "idle|Checked recently" : previous);
                return;
            }
            synchronized (AppUpdate.class) { offer = null; }
            prefs.edit().putLong("attempt", now).apply();
            staged(context).delete();
            ReleaseFeed.Release found = ReleaseFeed.latest(context);
            synchronized (AppUpdate.class) {
                offer = found;
                state = found == null ? "current|Up to date" : "ready|" + found.version;
            }
        } catch (Exception e) {
            report("error|Update check failed. Try again.");
        }
    }

    private static Signature signer(PackageInfo info) {
        if (info == null || info.signingInfo == null || info.signingInfo.hasMultipleSigners()) {
            return null;
        }
        Signature[] history = info.signingInfo.getSigningCertificateHistory();
        return history == null || history.length == 0 ? null : history[history.length - 1];
    }

    private static boolean sameApp(PackageInfo installed, PackageInfo apk) {
        Signature trusted = signer(installed);
        return trusted != null && trusted.equals(signer(apk))
                && installed.packageName.equals(apk.packageName);
    }

    private static boolean upgrade(PackageInfo installed, PackageInfo apk, String name) {
        return sameApp(installed, apk) && apk.getLongVersionCode() > installed.getLongVersionCode()
                && name.equals(apk.versionName);
    }

    private static void prepare(Context context, ReleaseFeed.Release release, boolean download) {
        File file = staged(context);
        boolean keep = false;
        try {
            if (download) ReleaseFeed.download(release, file);
            PackageManager pm = context.getPackageManager();
            String pkg = context.getPackageName();
            PackageInfo app = pm.getPackageInfo(pkg, PackageManager.GET_SIGNING_CERTIFICATES);
            PackageInfo apk = pm.getPackageArchiveInfo(file.getPath(), PackageManager.GET_SIGNING_CERTIFICATES);
            if (file.length() != release.size
                    || !upgrade(app, apk, ReleaseFeed.versionName(pkg, release.version))) {
                report("error|Incompatible update or signer");
                return;
            }
            if (!pm.canRequestPackageInstalls()) {
                keep = MAIN.post(() -> requestPermission(pkg));
                if (!keep) report("error|Could not open settings");
                return;
            }
            install(context, release, file);
        } catch (Exception e) {
            report("error|Update unavailable. Check again.");
        } finally {
            if (!keep) file.delete();
        }
    }

    // Only the activity that requested this action can present system UI.
    // In dual-screen mode the other window may have focus.
    private static Activity foreground() {
        Activity a;
        synchronized (AppUpdate.class) { a = owner.get(); }
        return a != null && !a.isFinishing() && !a.isDestroyed()
                && a.getWindow().getDecorView().isShown() ? a : null;
    }

    private static void requestPermission(String pkg) {
        Activity a = foreground();
        if (a != null) {
            try {
                a.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.fromParts("package", pkg, null)));
            } catch (RuntimeException ignored) {
                // Some firmware exposes this only through Android Settings.
            }
        }
        report("permission|Allow app installs, then retry");
    }

    private static void install(Context context, ReleaseFeed.Release release, File file)
            throws Exception {
        PackageInstaller installer = context.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params = new PackageInstaller.SessionParams(
                PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(context.getPackageName());
        params.setSize(release.size);
        if (Build.VERSION.SDK_INT >= 31) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
        }
        int id = installer.createSession(params);
        boolean committed = false;
        try (PackageInstaller.Session session = installer.openSession(id)) {
            // Hash the actual bytes staged into the session again, including
            // on a retry after the round trip through Android Settings.
            try (FileInputStream in = new FileInputStream(file);
                    OutputStream out = session.openWrite("base.apk", 0, release.size)) {
                ReleaseFeed.verify(release, in, out);
                session.fsync(out);
            }
            // PackageInstaller supplies status extras, so the callback must be
            // mutable. It targets a private receiver, never an implicit intent.
            Intent result = new Intent(context, Result.class);
            int flags = PendingIntent.FLAG_CANCEL_CURRENT;
            if (Build.VERSION.SDK_INT >= 31) flags |= PendingIntent.FLAG_MUTABLE;
            PendingIntent callback = PendingIntent.getBroadcast(context, id, result, flags);
            synchronized (AppUpdate.class) {
                installing = id;
                submitted = SystemClock.elapsedRealtime();
                state = "install|Confirm in Android";
            }
            session.commit(callback.getIntentSender());
            committed = true;
        } finally {
            if (!committed) {
                synchronized (AppUpdate.class) { installing = -1; }
                abandon(context, id);
            }
        }
    }

    private static void abandon(Context context, int id) {
        try {
            context.getPackageManager().getPackageInstaller().abandonSession(id);
        } catch (RuntimeException ignored) { /* Already closed. */ }
    }

    public static final class Result extends BroadcastReceiver {
        @Override public void onReceive(Context context, Intent intent) {
            int id = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1);
            int status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE);
            if (id < 0) return;
            if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                synchronized (AppUpdate.class) {
                    if (id != installing) return;
                    submitted = SystemClock.elapsedRealtime();
                }
                // System UI may take several frames to open. Never block the
                // rendering thread's status poll on this framework call.
                Activity a = foreground();
                Intent prompt = intent.getParcelableExtra(Intent.EXTRA_INTENT);
                if (a != null && prompt != null) {
                    try {
                        a.startActivity(prompt);
                        return;
                    } catch (RuntimeException ignored) { /* Retry from the app. */ }
                }
            }
            synchronized (AppUpdate.class) {
                if (id != installing) return;
                if (status == PackageInstaller.STATUS_PENDING_USER_ACTION) {
                    WORK.execute(() -> abandon(context, id));
                }
                installing = -1;
                state = status == PackageInstaller.STATUS_SUCCESS
                        ? "current|Update installed" : "error|Update not installed. Check again.";
            }
        }
    }

    // The smoke build exercises the real class loader, package signature,
    // rejection of a same-version APK and offline feed fixtures.
    private static String selfTest(Context context) {
        try {
            long now = 2 * INTERVAL;
            if (!canRefresh("current|Up to date") || !canRefresh("error|Offline")
                    || !canRefresh("ready|0.5.4") || canRefresh("permission|Retry")
                    || canRefresh("busy|Checking") || canRefresh("install|Confirm")
                    || !due(now, now - INTERVAL) || due(now, now - INTERVAL + 1)
                    || !due(now, 0) || !due(now, now + 1)) {
                return "error|Update timer self-test failed";
            }
            PackageManager pm = context.getPackageManager();
            PackageInfo app = pm.getPackageInfo(context.getPackageName(), PackageManager.GET_SIGNING_CERTIFICATES);
            PackageInfo apk = pm.getPackageArchiveInfo(context.getApplicationInfo().sourceDir,
                    PackageManager.GET_SIGNING_CERTIFICATES);
            if (sameApp(app, apk) && !upgrade(app, apk, app.versionName)) {
                apk.setLongVersionCode(app.getLongVersionCode() + 1);
                boolean valid = upgrade(app, apk, app.versionName)
                        && !upgrade(app, apk, app.versionName + ".wrong");
                apk.packageName += ".other";
                boolean wrongApp = !sameApp(app, apk);
                apk.packageName = app.packageName;
                apk.signingInfo = null;
                if (valid && wrongApp && !sameApp(app, apk) && ReleaseFeed.selfTest()) {
                    return "tested|OK";
                }
            }
        } catch (Exception ignored) { /* Report only the result, never package paths. */ }
        return "error|Update self-test failed";
    }
}
