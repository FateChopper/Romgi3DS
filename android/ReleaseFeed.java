package dev.fatechopper.romgi;

import android.content.Context;
import android.content.pm.PackageManager;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.regex.Pattern;
import javax.net.ssl.HttpsURLConnection;

/** Anonymous GitHub release checks. Called only on the updater's background thread. */
final class ReleaseFeed {
    private static final String APP = "dev.fatechopper.romgi";
    private static final String TEST = APP + ".preview";
    private static final String API =
            "https://api.github.com/repos/FateChopper/romgi/releases?per_page=100&page=";
    private static final String ASSETS = "https://github.com/FateChopper/romgi/releases/download/";
    private static final String NUMBER = "(?:0|[1-9][0-9]{0,8})";
    private static final Pattern VERSION = Pattern.compile(NUMBER + "\\." + NUMBER + "\\." + NUMBER);
    private static final int MAX_APK = 64 * 1024 * 1024;
    private static final int MAX_FEED = 2 * 1024 * 1024;

    static final class Release {
        final String version, sha256;
        final long size;
        private final String url;

        private Release(String version, String sha256, long size, String url) {
            this.version = version;
            this.sha256 = sha256;
            this.size = size;
            this.url = url;
        }
    }

    static String versionName(String packageName, String version) {
        return TEST.equals(packageName) ? "Beta " + version.replaceFirst("\\.0$", "") : version;
    }

    private static int compare(String a, String b) {
        String[] x = a.split("\\."), y = b.split("\\.");
        for (int i = 0; i < 3; i++) {
            int order = Integer.compare(Integer.parseInt(x[i]), Integer.parseInt(y[i]));
            if (order != 0) return order;
        }
        return 0;
    }

    // Public prereleases are included. GitHub's /latest excludes all the beta tags.
    static Release latest(Context context) throws IOException {
        String pkg = context.getPackageName();
        try {
            String installed = context.getPackageManager().getPackageInfo(pkg, 0).versionName;
            JSONArray releases = new JSONArray();
            for (int page = 1; page <= 4; page++) {
                HttpsURLConnection conn = open(new URL(API + page), "application/vnd.github+json");
                try {
                    if (conn.getResponseCode() != 200) throw new IOException("Feed unavailable");
                    ByteArrayOutputStream body = new ByteArrayOutputStream();
                    try (InputStream in = conn.getInputStream()) {
                        copy(in, body, MAX_FEED, null, 20);
                    }
                    JSONArray batch = new JSONArray(body.toString(StandardCharsets.UTF_8.name()));
                    for (int i = 0; i < batch.length(); i++) releases.put(batch.getJSONObject(i));
                    if (batch.length() < 100) return select(pkg, installed, releases);
                } finally {
                    conn.disconnect();
                }
            }
            throw new IOException("Incomplete release list");
        } catch (PackageManager.NameNotFoundException | JSONException e) {
            throw new IOException("Cannot read update information");
        }
    }

    static Release select(String pkg, String installed, JSONArray releases) throws IOException {
        boolean test = TEST.equals(pkg);
        if ((!test && !APP.equals(pkg)) || installed == null) throw new IOException("Unknown app");
        String current = installed;
        if (test && current.startsWith("Beta ")) {
            current = current.substring(5);
            if (current.indexOf('.') == current.lastIndexOf('.')) current += ".0";
        }
        if (!VERSION.matcher(current).matches()) throw new IOException("Unknown version");
        String prefix = test ? "test-v" : "v";
        String file = test ? "Romgi3Ds-Test-arm64.apk" : "Romgi3Ds-arm64.apk";
        String highest = null;
        JSONObject candidate = null;
        for (int i = 0; i < releases.length(); i++) {
            JSONObject item = releases.optJSONObject(i);
            if (item == null || !Boolean.FALSE.equals(item.opt("draft"))) continue;
            String tag = item.optString("tag_name", "");
            if (!tag.startsWith(prefix)) continue;
            String version = tag.substring(prefix.length());
            if (!VERSION.matcher(version).matches()) continue;
            if (highest == null || compare(version, highest) > 0) {
                highest = version;
                candidate = item;
            }
        }
        if (candidate == null) throw new IOException("No published release for this app");
        if (compare(highest, current) <= 0) return null;
        // Never silently fall back to an older release if the newest upload is incomplete.
        JSONArray assets = candidate.optJSONArray("assets");
        String url = ASSETS + prefix + highest + "/" + file;
        Release found = null;
        for (int i = 0; assets != null && i < assets.length(); i++) {
            JSONObject asset = assets.optJSONObject(i);
            if (asset == null || !file.equals(asset.opt("name"))) continue;
            String digest = asset.optString("digest", "");
            Object bytes = asset.opt("size");
            long size = bytes instanceof Integer || bytes instanceof Long ? ((Number) bytes).longValue() : -1;
            if (found != null || !url.equals(asset.opt("browser_download_url"))
                    || !"uploaded".equals(asset.opt("state")) || size <= 0 || size > MAX_APK
                    || !digest.matches("sha256:[a-f0-9]{64}")) {
                throw new IOException("Invalid update asset");
            }
            found = new Release(highest, digest.substring(7), size, url);
        }
        if (found == null) throw new IOException("Missing update asset");
        return found;
    }

    private static HttpsURLConnection open(URL url, String accept) throws IOException {
        HttpsURLConnection conn = (HttpsURLConnection) url.openConnection();
        conn.setInstanceFollowRedirects(false);
        conn.setConnectTimeout(10000);
        conn.setReadTimeout(15000);
        conn.setUseCaches(false);
        conn.setRequestProperty("User-Agent", "Romgi3Ds-Android");
        conn.setRequestProperty("Accept", accept);
        return conn;
    }

    static URL assetRedirect(String location) throws IOException {
        if (location == null) throw new IOException("Missing release redirect");
        URL url = new URL(location);
        if (!"https".equals(url.getProtocol()) || url.getPort() != -1 || url.getUserInfo() != null
                || !("release-assets.githubusercontent.com".equals(url.getAuthority())
                    || "objects.githubusercontent.com".equals(url.getAuthority()))) {
            throw new IOException("Unexpected release redirect");
        }
        return url;
    }

    static void download(Release release, File destination) throws IOException {
        URL url = new URL(release.url);
        for (int hop = 0; hop <= 1; hop++) {
            HttpsURLConnection conn = open(url, "application/octet-stream");
            try {
                int code = conn.getResponseCode();
                if (hop == 0 && (code == 302 || code == 307)) {
                    url = assetRedirect(conn.getHeaderField("Location"));
                    continue;
                }
                if (code != 200) throw new IOException("Download unavailable");
                try (InputStream in = conn.getInputStream();
                        OutputStream out = new FileOutputStream(destination)) {
                    verify(release, in, out);
                } catch (IOException failure) {
                    destination.delete();
                    throw failure;
                }
                return;
            } finally {
                conn.disconnect();
            }
        }
        throw new IOException("Too many redirects");
    }

    static void verify(Release release, InputStream in, OutputStream out) throws IOException {
        MessageDigest sha;
        try {
            sha = MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException e) {
            throw new IOException("SHA-256 unavailable");
        }
        long count = copy(in, out, release.size, sha, 180);
        StringBuilder actual = new StringBuilder(64);
        for (byte b : sha.digest()) {
            actual.append(Character.forDigit((b & 255) >>> 4, 16));
            actual.append(Character.forDigit(b & 15, 16));
        }
        if (count != release.size || !release.sha256.contentEquals(actual)) {
            throw new IOException("Update checksum mismatch");
        }
    }

    private static long copy(InputStream in, OutputStream out, long limit,
                             MessageDigest digest, int seconds) throws IOException {
        byte[] buffer = new byte[32768];
        long count = 0, start = System.nanoTime();
        for (int n; (n = in.read(buffer)) != -1; ) {
            count += n;
            if (count > limit || System.nanoTime() - start > seconds * 1_000_000_000L) {
                throw new IOException("Update transfer exceeded limits");
            }
            if (digest != null) digest.update(buffer, 0, n);
            out.write(buffer, 0, n);
        }
        return count;
    }

    // The test class is packaged only in the emulator build.
    static boolean selfTest() throws Exception {
        return Boolean.TRUE.equals(Class.forName("dev.fatechopper.romgi.ReleaseFeedTest")
                .getMethod("run").invoke(null));
    }
}
