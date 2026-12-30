package dev.fatechopper.romgi;

import android.view.Display;
import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

/** Offline fixtures compiled into the Android smoke build only. */
public final class ReleaseFeedTest {
    private static final String APP = "dev.fatechopper.romgi3ds";
    private static final String TEST = APP + ".preview";
    private static final String SHA = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    private static JSONObject release(String tag) throws Exception {
        String name = tag.startsWith("test-") ? "Romgi3Ds-Test-arm64.apk" : "Romgi3Ds-arm64.apk";
        String link = "https://github.com/FateChopper/Romgi3DS/releases/download/" + tag + "/" + name;
        JSONObject asset = new JSONObject().put("name", name).put("state", "uploaded")
                .put("digest", "sha256:" + SHA).put("size", 3).put("browser_download_url", link);
        return new JSONObject().put("tag_name", tag).put("draft", false)
                .put("prerelease", true).put("assets", new JSONArray().put(asset));
    }

    private static void require(boolean valid) {
        if (!valid) throw new AssertionError("Unexpected update result");
    }

    private interface Attempt { void run() throws Exception; }

    private static void reject(Attempt attempt) throws Exception {
        try {
            attempt.run();
        } catch (IOException expected) {
            return;
        }
        throw new AssertionError("Unsafe update was accepted");
    }

    private static void badAsset(String key, Object value) throws Exception {
        JSONObject item = release("v0.6.1");
        item.optJSONArray("assets").optJSONObject(0).put(key, value);
        reject(() -> ReleaseFeed.select(APP, "0.5.3",
                new JSONArray().put(item).put(release("v0.6.0"))));
    }

    private static void verify(ReleaseFeed.Release release, String data) throws IOException {
        byte[] raw = data.getBytes(StandardCharsets.US_ASCII);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ReleaseFeed.verify(release, new ByteArrayInputStream(raw), out);
        require(java.util.Arrays.equals(raw, out.toByteArray()));
    }

    public static boolean run() throws Exception {
        // Smoke builds also exercise the lower window gate without depending
        // on which display flags the emulator assigns to overlay displays.
        require(PanelPresentation.canTryWindow(0, 1240, 1080));
        require(PanelPresentation.canTryWindow(0, 1080, 1240));
        require(!PanelPresentation.canTryWindow(0, 1240, 1081));
        require(!PanelPresentation.canTryWindow(0, 1920, 1080));
        require(PanelPresentation.canTryWindow(Display.FLAG_PRESENTATION, 744, 648));
        require(!PanelPresentation.canTryWindow(Display.FLAG_PRIVATE, 1240, 1080));
        require(!PanelPresentation.canTryWindow(
                Display.FLAG_PRIVATE | Display.FLAG_PRESENTATION, 1080, 1240));

        JSONArray releases = new JSONArray()
                .put(release("v0.5.10")).put(release("v0.5.9")).put(release("test-v0.7.0"))
                .put(release("v0.6.0").put("draft", true)).put(release("v0.8.0-rc"))
                .put(release("v0.05.11")).put(release("v999999999999.0.0"));
        JSONArray cutover = new JSONArray().put(release("v0.4.1"))
                .put(release("test-v0.5.1")).put(release("v0.5.8"));
        require(ReleaseFeed.select(APP, "0.5.8", cutover) == null);
        reject(() -> ReleaseFeed.select("dev.fatechopper.romgi", "0.4.1", cutover));
        reject(() -> ReleaseFeed.select("dev.fatechopper.romgi.preview", "0.5.1", cutover));
        JSONArray renamed = new JSONArray().put(release("v0.5.13")).put(release("v0.5.14"));
        require("0.5.14".equals(ReleaseFeed.select(APP, "0.5.13", renamed).version));
        require(ReleaseFeed.select(APP, "0.5.14", renamed) == null);
        ReleaseFeed.Release next = ReleaseFeed.select(APP, "0.5.8", releases);
        require("0.5.10".equals(next.version) && next.size == 3 && SHA.equals(next.sha256));
        require(ReleaseFeed.select(APP, "0.5.10", releases) == null);
        require(ReleaseFeed.select(APP, "1.0.0", releases) == null);
        require("1.0.0".equals(ReleaseFeed.versionName(APP, "1.0.0")));
        reject(() -> ReleaseFeed.versionName(TEST, "1.0.0"));
        reject(() -> ReleaseFeed.select(TEST, "Beta 0.5.3", releases));
        reject(() -> ReleaseFeed.select(TEST, "0.5.3", releases));
        reject(() -> ReleaseFeed.select(APP, "0.5.3", new JSONArray().put(release("test-v0.7.0"))));
        reject(() -> ReleaseFeed.select("other.app", "0.5.3", releases));
        reject(() -> ReleaseFeed.select(APP, "Beta 0.5.3", releases));
        badAsset("name", "Romgi3Ds-Test-arm64.apk");
        badAsset("state", "open");
        badAsset("size", 0);
        badAsset("size", 100_000_000);
        badAsset("size", 3.5);
        badAsset("digest", "sha256:0123");
        badAsset("digest", null);
        badAsset("browser_download_url", "https://github.com/other/romgi/releases/download/v0.6.1/Romgi3Ds-arm64.apk");
        badAsset("browser_download_url", "https://github.com/FateChopper/romgi/releases/download/v0.6.1/Romgi3Ds-arm64.apk");
        String cdn = "release-assets.githubusercontent.com";
        ReleaseFeed.assetRedirect("https://" + cdn + "/a");
        reject(() -> ReleaseFeed.assetRedirect("http://" + cdn + "/a"));
        reject(() -> ReleaseFeed.assetRedirect("https://" + cdn + ".example.org/a"));
        reject(() -> ReleaseFeed.assetRedirect("https://user@" + cdn + "/a"));
        reject(() -> ReleaseFeed.assetRedirect("https://" + cdn + ":444/a"));
        verify(next, "abc");
        reject(() -> verify(next, "ab"));
        reject(() -> verify(next, "abd"));
        reject(() -> verify(next, "abcd"));
        return true;
    }
}
