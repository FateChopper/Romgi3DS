package dev.fatechopper.romgi;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.os.storage.StorageManager;
import android.os.storage.StorageVolume;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** A single user-selected local tree. The download queue retains its private original. */
public final class RomFolders {
    private static final int ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION
            | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final String OFF = "off|Choose your ROMs folder";
    private static final String LOST = "error|Folder access lost. Choose again.";
    private static final String PICK = "busy|Choosing folder…";
    private static final String DEFAULT = "primary:Download/Roms";
    private static final ExecutorService SETTINGS = Executors.newSingleThreadExecutor();
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    private static final Object FILES = new Object();
    private static volatile Target selected;
    private static String state;
    private static long generation;

    private RomFolders() {}

    private static final class Target {
        final Uri tree;
        final long id;
        Target(Uri tree, long id) {
            this.tree = tree;
            this.id = id;
        }
    }

    private static SharedPreferences prefs(Context app) {
        return app.getSharedPreferences("rom-folders", Context.MODE_PRIVATE);
    }

    // Poll, choose, disconnect or run offline tests. No provider calls on the render thread.
    public static synchronized String action(Activity host, int op) {
        if (op == 5) return Rules.test() ? "tested|OK" : "error|Folder self-test failed";
        Context app = host.getApplicationContext();
        if (state == null) {
            long token = ++generation;
            state = "busy|Loading folder…";
            SETTINGS.execute(() -> restore(app, token));
        } else if (op == 1 && selected == null && !state.startsWith("busy|")) {
            // A retained Activity may deliver a result from a previous process.
            // Its token must never be recreated by restarting a local counter.
            long token = generation = UUID.randomUUID().getMostSignificantBits();
            state = PICK;
            WeakReference<Activity> caller = new WeakReference<>(host);
            SETTINGS.execute(() -> {
                if (!choosing(token)) return;
                String initial = suggest(app);
                MAIN.post(() -> launch(caller.get(), token, initial));
            });
        } else if (op == 2 && (selected != null || PICK.equals(state))) {
            // Invalidate queued work immediately. Keep the grant just long enough
            // for the active writer to clean up its own incomplete document.
            long token = ++generation;
            selected = null;
            state = "busy|Disconnecting folder…";
            SETTINGS.execute(() -> {
                synchronized (FILES) {
                    try {
                        forget(app);
                        finishRequest(token, null, OFF);
                    } catch (Exception e) {
                        finishRequest(token, null, "error|Could not clear folder access");
                    }
                }
            });
        }
        return state;
    }

    // Probe only conventional directory names after an explicit Choose request.
    // Scoped storage may hide these paths. A hint never grants access to them.
    static String suggest(Context app) {
        try {
            StorageManager manager = app.getSystemService(StorageManager.class);
            if (manager == null) return DEFAULT;
            File match = null;
            String hint = DEFAULT;
            for (StorageVolume volume : manager.getStorageVolumes()) {
                if (!Environment.MEDIA_MOUNTED.equals(volume.getState())) continue;
                if (!volume.isPrimary() && !volume.isRemovable()) continue;
                File root = volume.getDirectory();
                String id = volume.isPrimary() ? "primary" : volume.getUuid();
                if (root == null || id == null || !id.matches("[A-Za-z0-9-]+")) continue;
                for (String path : new String[]{"Roms", "ROMs", "roms",
                        "Download/Roms", "Download/ROMs", "Download/roms"}) {
                    File file = new File(root, path);
                    if (!Files.isDirectory(file.toPath(), LinkOption.NOFOLLOW_LINKS)
                            || !file.canRead() || Files.isSymbolicLink(file.getParentFile().toPath())) continue;
                    if (match != null) {
                        // Case-insensitive volumes may expose one folder under all spellings.
                        if (!Files.isSameFile(match.toPath(), file.toPath())) return DEFAULT;
                    } else {
                        match = file;
                        hint = id + ":" + path;
                    }
                }
            }
            return hint;
        } catch (IOException | RuntimeException inaccessible) {
            return DEFAULT;
        }
    }

    private static void launch(Activity host, long token, String initial) {
        if (!choosing(token)) return;
        if (host != null && !host.isFinishing() && !host.isDestroyed()) {
            try {
                host.startActivity(new Intent(host, Picker.class)
                        .putExtra("request", token).putExtra("initial", initial));
                return;
            } catch (RuntimeException ignored) { /* No picker on this device. */ }
        }
        finishRequest(token, null, "error|Folder picker unavailable");
    }

    private static synchronized boolean choosing(long token) {
        return token == generation && PICK.equals(state);
    }

    private static synchronized boolean finishRequest(long token, Target target, String message) {
        if (token != generation) return false;
        selected = target;
        state = message;
        return true;
    }

    private static void release(ContentResolver resolver, Uri tree) {
        try {
            resolver.releasePersistableUriPermission(tree, ACCESS);
        } catch (SecurityException ignored) { /* Already revoked. */ }
    }

    private static void forget(Context app) throws IOException {
        SharedPreferences store = prefs(app);
        String previous = store.getString("tree", null);
        if (previous != null) release(app.getContentResolver(), Uri.parse(previous));
        if (!store.edit().clear().commit()) throw new IOException();
    }

    private static boolean granted(ContentResolver resolver, Uri tree) {
        for (UriPermission p : resolver.getPersistedUriPermissions()) {
            if (tree.equals(p.getUri()) && p.isReadPermission() && p.isWritePermission()) return true;
        }
        return false;
    }

    private static boolean treeRoot(Uri uri) {
        // isTreeUri also accepts /tree/<id>/document/<id> document handles.
        return "content".equals(uri.getScheme()) && DocumentsContract.isTreeUri(uri)
                && !uri.toString().contains("/document/");
    }

    private static void restore(Context app, long token) {
        try {
            SharedPreferences store = prefs(app);
            String raw = store.getString("tree", null);
            long id = store.getLong("id", 0);
            Uri tree = raw == null ? null : Uri.parse(raw);
            ContentResolver resolver = app.getContentResolver();
            // Only the ROM picker takes persistent read/write tree grants.
            // A process death between taking one and committing its preferences
            // must not leave the app with untracked access to that folder.
            boolean present = false;
            for (UriPermission p : resolver.getPersistedUriPermissions()) {
                Uri uri = p.getUri();
                if (!p.isReadPermission() || !p.isWritePermission() || !treeRoot(uri)) continue;
                if (id > 0 && uri.equals(tree)) present = true;
                else release(resolver, uri);
            }
            if (raw == null) {
                finishRequest(token, null, OFF);
                return;
            }
            if (!present) {
                store.edit().clear().commit();
                finishRequest(token, null, LOST);
                return;
            }
            Target target = new Target(tree, id);
            // An SD card can be absent at startup. Keep its identity so it can
            // be retried later or explicitly disconnected without misrouting.
            finishRequest(token, target, "ready|" + target.id + "|" + store.getString("label", "ROMs"));
        } catch (Exception e) {
            finishRequest(token, null, LOST);
        }
    }

    // A private activity owns the result because NativeActivity is shared by
    // both screens. Ignore stale results after disconnect or process recreation.
    public static final class Picker extends Activity {
        private long token;
        @Override protected void onCreate(Bundle saved) {
            super.onCreate(saved);
            token = getIntent().getLongExtra("request", 0);
            if (!choosing(token)) {
                finish();
                return;
            }
            if (saved != null) return;
            try {
                Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
                        .putExtra(Intent.EXTRA_LOCAL_ONLY, true)
                        .addFlags(ACCESS | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION
                                | Intent.FLAG_GRANT_PREFIX_URI_PERMISSION);
                String initial = getIntent().getStringExtra("initial");
                pick.putExtra(DocumentsContract.EXTRA_INITIAL_URI,
                        DocumentsContract.buildDocumentUri("com.android.externalstorage.documents",
                                initial != null ? initial : DEFAULT));
                startActivityForResult(pick, 1);
            } catch (RuntimeException e) {
                finishRequest(token, null, "error|Folder picker unavailable");
                finish();
            }
        }

        @Override protected void onActivityResult(int request, int result, Intent data) {
            super.onActivityResult(request, result, data);
            if (!choosing(token)) { finish(); return; }
            if (request != 1 || result != RESULT_OK || data == null || data.getData() == null) {
                finishRequest(token, null, OFF);
                finish();
                return;
            }
            Uri tree = data.getData();
            if ((data.getFlags() & ACCESS) != ACCESS || !treeRoot(tree)) {
                finishRequest(token, null, "error|Choose a writable folder");
                finish();
                return;
            }
            // Acquire the persistent grant while this activity still holds the
            // temporary result. Leave all queries and disk I/O to the worker.
            try {
                getContentResolver().takePersistableUriPermission(tree, ACCESS);
            } catch (RuntimeException denied) {
                finishRequest(token, null, "error|Android denied folder access");
                finish();
                return;
            }
            Context app = getApplicationContext();
            long requestToken = token;
            SETTINGS.execute(() -> connect(app, tree, requestToken));
            finish();
        }
    }

    private static void connect(Context app, Uri tree, long token) {
        ContentResolver resolver = app.getContentResolver();
        try {
            if (!choosing(token) || !granted(resolver, tree)) throw new IOException();
            Entry root = info(resolver, root(tree));
            if (!root.directory) throw new IOException();
            String label = root.name.replaceAll("[\\p{Cntrl}|]", " ").trim();
            if (label.isEmpty() || label.length() > 80) label = "ROMs";
            long id = UUID.randomUUID().getLeastSignificantBits() & Long.MAX_VALUE;
            if (id == 0 || !prefs(app).edit().putString("tree", tree.toString())
                    .putLong("id", id).putString("label", label).commit()) throw new IOException();
            if (finishRequest(token, new Target(tree, id), "ready|" + id + "|" + label)) return;
        } catch (Exception e) {
            finishRequest(token, null, "error|Cannot access this folder");
        }
        release(resolver, tree);
    }

    /** Platform IDs and names from the original app, plus common frontend aliases. */
    static final class Rules {
        private static final String[] GROUPS = {
            "nes nintendoentertainmentsystem", "famicom fc", "fds famicomdisksystem",
            "snes supernes supernintendo supernintendoentertainmentsystem", "sfc superfamicom",
            "n64 nintendo64", "ndd n64dd nintendo64dd", "gc ngc gamecube nintendogamecube",
            "wii nintendowii", "wiiu nintendowiiu", "switch nintendoswitch nx nsw",
            "gb gameboy nintendogameboy", "gbc gameboycolor nintendogameboycolor",
            "gba gameboyadvance nintendogameboyadvance", "vb virtualboy",
            "nds ds nintendods", "3ds nintendo3ds", "n3ds newnintendo3ds", "min pokemonmini",
            "psx ps1 playstation playstation1 sonyplaystation", "ps2 playstation2 sonyplaystation2",
            "ps3 playstation3 sonyplaystation3", "ps4 playstation4", "ps5 playstation5",
            "psp playstationportable sonypsp", "psv psvita vita playstationvita",
            "xbox microsoftxbox", "x360 xbox360", "xboxone", "xboxsx xboxseriesx",
            "sms mastersystem segamastersystem", "sg1000", "genesis smd megadrive md segagenesis segamegadrive",
            "segacd scd megacd", "32x sega32x", "saturn sat segasaturn", "dc dreamcast segadreamcast",
            "gg gamegear segagamegear", "atari2600 a26 2600", "atari5200 a52 5200", "atari7800 a78 7800",
            "jag jaguar atarijaguar", "jcd jaguarcd atarijaguarcd", "lynx atarilynx",
            "pce pcengine", "tg16 turbografx16", "pcfx", "pc98", "tgcd turbografxcd", "sgx supergrafx",
            "neogeo ng", "ngp neogeopocket", "ngpc neogeopocketcolor", "ngcd neogeocd",
            "3do", "cdi", "cv colecovision", "intv intellivision", "msx", "msx2",
            "wonderswan ws", "wsc wonderswancolor", "amiga", "fmt fmtowns", "pip pippin",
            "apple2 appleii", "c64 commodore64", "dos", "pc", "arcade mame", "fbneo finalburnneo"
        };
        private static final Map<String, String> ALIASES = new HashMap<>();
        static {
            for (String aliases : GROUPS) {
                for (String id : aliases.split(" ")) ALIASES.put(id, aliases);
            }
        }

        static String key(String name) {
            if (name == null || name.length() > 128 || !name.matches("[A-Za-z0-9][A-Za-z0-9 _-]*")) return "";
            return name.toLowerCase(Locale.ROOT).replace(" ", "").replace("-", "").replace("_", "");
        }
        static String group(String key) {
            return ALIASES.getOrDefault(key, "");
        }

        static boolean scanFolder(boolean atRoot, String name) {
            return atRoot && group("switch").equals(group(key(name)));
        }

        static boolean switchFile(String name) {
            if (name == null || name.length() <= 4 || name.length() > 255 || name.startsWith(".")
                    || !name.equals(name.trim()) || name.contains("/") || name.contains("\\")
                    || name.contains(":") || name.contains("..")) return false;
            String suffix = name.substring(name.length() - 4).toLowerCase(Locale.ROOT);
            if (!suffix.equals(".nsp") && !suffix.equals(".nsz")
                    && !suffix.equals(".xci") && !suffix.equals(".xcz")) return false;
            return name.codePoints().noneMatch(c -> Character.isISOControl(c)
                    || Character.getType(c) == Character.FORMAT
                    || Character.getType(c) == Character.SURROGATE
                    || c == 0x2028 || c == 0x2029);
        }

        // Prefer a single exact folder. Never pick an arbitrary alias from a tie.
        static final class Match {
            final String exact;
            final String aliases;
            int rank;
            boolean ambiguous;
            Match(String name, boolean folder) {
                exact = name;
                aliases = folder ? group(key(name)) : "";
            }
            boolean take(String candidate) {
                int score = exact.equalsIgnoreCase(candidate) ? 2 :
                        !aliases.isEmpty() && aliases.equals(group(key(candidate))) ? 1 : 0;
                if (score == 0 || score < rank) return false;
                ambiguous = score == rank;
                rank = score;
                return !ambiguous;
            }
        }

        static boolean test() {
            Match ds = new Match("nds", true);
            Match ps = new Match("psx", true);
            Match file = new Match("Game.gba", false);
            return !ds.take("Nintendo 3DS") && ds.take("Nintendo DS") && !ds.take("DS")
                    && ds.ambiguous && ds.take("NDS") && !ds.ambiguous
                    && ps.take("PlayStation") && !ps.take("ps2") && !ps.take("PS1") && ps.ambiguous
                    && !file.take("Game-gba") && file.take("game.GBA")
                    && group(key("../gba")).isEmpty() && group(key("TorBox")).isEmpty()
                    && !group(key("New Nintendo 3DS")).equals(group(key("3ds")))
                    && new Match("gba", true).take("Game Boy Advance")
                    && new Match("gc", true).take("GameCube")
                    && new Match("switch", true).take("Nintendo Switch")
                    && new Match("NX", true).take("Nintendo-Switch")
                    && new Match("nsw", true).take("Switch")
                    && group(key("NSW")).startsWith("switch ")
                    && scanFolder(true, "Switch") && scanFolder(true, "Nintendo Switch")
                    && scanFolder(true, "NX") && scanFolder(true, "NSW")
                    && !scanFolder(true, "NES") && !scanFolder(false, "Switch")
                    && !scanFolder(true, "../Switch")
                    && switchFile("Game [0100abcdef123000].NSP") && switchFile("Game.nsz")
                    && switchFile("Game.xci") && switchFile("遊び.XcZ")
                    && !switchFile(".nsp") && !switchFile(".hidden.xci")
                    && !switchFile("Game.nsp.zip") && !switchFile("Homebrew.nro")
                    && !switchFile("../Game.xci") && !switchFile("folder\\game.nsp")
                    && !switchFile("folder:game.nsp") && !switchFile("game..nsp")
                    && !switchFile("Game\nbad.xcz") && !switchFile("Game\u202e.nsz");
        }
    }

    private static final String[] COLUMNS = { Document.COLUMN_DOCUMENT_ID,
            Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE, Document.COLUMN_FLAGS };

    private static Uri root(Uri tree) {
        return DocumentsContract.buildDocumentUriUsingTree(tree, DocumentsContract.getTreeDocumentId(tree));
    }

    private static final class Entry {
        static final String TEMP_MIME = "application/octet-stream";
        final Uri uri;
        final String name;
        final String mime;
        final boolean directory;
        final int flags;
        Entry(Uri parent, Cursor row) throws IOException {
            String id = row.getString(0);
            name = row.getString(1);
            mime = row.getString(2);
            if (id == null || id.isEmpty() || name == null || mime == null
                    || mime.codePoints().allMatch(Character::isWhitespace)) throw new IOException();
            uri = DocumentsContract.buildDocumentUriUsingTree(parent, id);
            directory = Document.MIME_TYPE_DIR.equals(mime.trim());
            flags = row.getInt(3);
        }

        // A provider can report an unknown or malformed type instead of a directory.
        // Only the exact name and type requested at creation identify our temporary file.
        boolean matchesTemporary(String expectedName) {
            return expectedName.equals(name) && TEMP_MIME.equals(mime);
        }
    }

    private static Entry info(ContentResolver resolver, Uri uri) throws IOException {
        if (uri == null) throw new IOException();
        try (Cursor row = resolver.query(uri, COLUMNS, null, null, null)) {
            if (row == null || !row.moveToFirst()) throw new IOException();
            Entry e = new Entry(uri, row);
            if (!e.uri.equals(uri) || row.moveToNext()) throw new IOException();
            return e;
        }
    }

    private static final class Conflict extends IOException {
        Conflict(String message) { super(message); }
    }

    private static void active(Target target) throws IOException {
        if (target != selected) throw new IOException();
    }

    private static void checkListing(Cursor cursor) throws IOException {
        if (cursor == null || cursor.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)
                || cursor.getExtras().containsKey(DocumentsContract.EXTRA_ERROR)) throw new IOException();
    }

    // Called by the Rust scan worker. Only display names cross JNI. Rules.switchFile
    // rejects line breaks, so each returned line is exactly one complete filename.
    public static String scanSwitch(Context context, long selectionId) {
        Target target = selected;
        if (target == null || target.id != selectionId) return "error|Folder selection changed";
        try {
            ContentResolver resolver = context.getApplicationContext().getContentResolver();
            if (!granted(resolver, target.tree)) return LOST;
            ArrayList<Uri> folders = new ArrayList<>();
            folders.add(root(target.tree));
            int entries = 0, files = 0;
            StringBuilder names = new StringBuilder("ok|");
            for (int i = 0; i < folders.size(); i++) {
                active(target);
                Uri parent = folders.get(i);
                Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(
                        target.tree, DocumentsContract.getDocumentId(parent));
                try (Cursor cursor = resolver.query(children, COLUMNS, null, null, null)) {
                    checkListing(cursor);
                    while (cursor.moveToNext()) {
                        active(target);
                        if (++entries > 32768) return "error|Over 32,768 entries. Choose a smaller folder.";
                        String name = cursor.getString(1);
                        if (Document.MIME_TYPE_DIR.equals(cursor.getString(2))) {
                            if (Rules.scanFolder(i == 0, name)) {
                                if (folders.size() > 16) return "error|Over 16 Switch folders. Narrow the selection.";
                                folders.add(new Entry(parent, cursor).uri);
                            }
                        } else if ((cursor.getInt(3) & (Document.FLAG_VIRTUAL_DOCUMENT
                                | Document.FLAG_PARTIAL)) == 0 && Rules.switchFile(name)) {
                            if (++files > 4096) return "error|Over 4,096 Switch files. Choose a smaller folder.";
                            names.append(name).append('\n');
                        }
                    }
                }
            }
            active(target);
            return names.toString();
        } catch (Exception e) {
            return "error|Could not scan. Check folder access.";
        }
    }

    private static Entry find(ContentResolver resolver, Target target, Uri parent, String name,
                              boolean folder) throws IOException {
        active(target);
        Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(
                target.tree, DocumentsContract.getDocumentId(parent));
        Rules.Match match = new Rules.Match(name, folder);
        Entry result = null;
        try (Cursor cursor = resolver.query(children, COLUMNS, null, null, null)) {
            checkListing(cursor);
            while (cursor.moveToNext()) {
                active(target);
                String candidate = cursor.getString(1);
                if (candidate == null) throw new IOException();
                if (match.take(candidate)) result = new Entry(parent, cursor);
            }
        }
        if (match.ambiguous) throw new Conflict(folder ? "Multiple system folders" : "Multiple files match");
        if (result != null && result.directory != folder) throw new Conflict("Name already in use");
        return result;
    }

    private static Uri destination(ContentResolver resolver, Target target, String platform)
            throws IOException {
        Uri base = root(target.tree);
        Entry folder = find(resolver, target, base, platform, true);
        if (folder == null) {
            String canonical = Rules.group(Rules.key(platform)).split(" ")[0];
            active(target);
            Uri created = DocumentsContract.createDocument(resolver, base, Document.MIME_TYPE_DIR, canonical);
            folder = find(resolver, target, base, platform, true);
            if (folder == null || !folder.uri.equals(created) || !canonical.equals(folder.name)) {
                throw new Conflict("Could not create system folder");
            }
        }
        if (folder.uri.equals(base)) throw new IOException();
        return folder.uri;
    }

    private static File source(Context app, String path, long expected, String platform) throws IOException {
        File file = new File(path);
        File job = file.getParentFile();
        File system = job == null ? null : job.getParentFile();
        File roms = system == null ? null : system.getParentFile();
        if (roms == null || !job.getName().matches("[0-9]+")
                || !system.getName().equals(platform)
                || !file.getName().matches("[^./\\\\][^/\\\\]*")
                || file.getName().contains("..") || file.getName().matches(".*[\\p{Cntrl}].*")
                || expected <= 0 || expected > 128L * 1024 * 1024 * 1024
                || file.length() != expected || !Files.isRegularFile(file.toPath(), LinkOption.NOFOLLOW_LINKS)
                || Files.isSymbolicLink(job.toPath()) || Files.isSymbolicLink(system.toPath())
                || Files.isSymbolicLink(roms.toPath())) throw new IOException();
        File external = app.getExternalFilesDir(null);
        File actual = roms.getCanonicalFile();
        if (!actual.equals(new File(app.getFilesDir(), "Roms").getCanonicalFile())
                && (external == null || !actual.equals(new File(external, "Roms").getCanonicalFile()))) {
            throw new IOException();
        }
        return file;
    }

    // Hash both sides, including the bytes read back from the provider. A
    // short write must never make an incomplete game visible under its name.
    private static byte[] stream(Target target, InputStream input, OutputStream output, long expected)
            throws Exception {
        if (input == null) throw new IOException();
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        byte[] buffer = new byte[128 * 1024];
        long total = 0;
        for (int n; (n = input.read(buffer)) != -1;) {
            active(target);
            if (n <= 0 || (total += n) > expected) throw new IOException();
            digest.update(buffer, 0, n);
            if (output != null) output.write(buffer, 0, n);
        }
        active(target);
        if (total != expected) throw new IOException();
        return digest.digest();
    }

    // A provider match alone cannot detect a same-size edit to the private
    // package. Check the original job digest even on an already-filed retry.
    private static byte[] sourceDigest(Target target, InputStream input, OutputStream output,
                                       long expected, String sha256) throws Exception {
        byte[] digest = stream(target, input, output, expected);
        if (sha256 != null) {
            StringBuilder hex = new StringBuilder(64);
            for (byte b : digest) {
                hex.append(Character.forDigit((b & 0xff) >>> 4, 16));
                hex.append(Character.forDigit(b & 0xf, 16));
            }
            if (!sha256.equalsIgnoreCase(hex.toString())) throw new Conflict("File changed. Copy not saved.");
        }
        return digest;
    }

    private static boolean matches(ContentResolver resolver, Target target, Uri uri,
                                   long expected, byte[] digest) throws Exception {
        try (InputStream input = resolver.openInputStream(uri)) {
            return MessageDigest.isEqual(digest, stream(target, input, null, expected));
        }
    }

    private static String write(ContentResolver resolver, Target target, Uri folder, File source,
                                long expected, String sha256) throws Exception {
        String name = source.getName();
        Entry previous = find(resolver, target, folder, name, false);
        try (InputStream input = Files.newInputStream(source.toPath(), LinkOption.NOFOLLOW_LINKS)) {
            if (previous != null) {
                byte[] digest = sourceDigest(target, input, null, expected, sha256);
                if (!matches(resolver, target, previous.uri, expected, digest)) {
                    throw new Conflict("File already exists");
                }
                return "saved|Already filed";
            }

            String partial = "romgi-" + UUID.randomUUID() + ".part";
            if (find(resolver, target, folder, partial, false) != null) throw new IOException();
            active(target);
            Uri created = DocumentsContract.createDocument(resolver, folder, Entry.TEMP_MIME, partial);
            if (created == null || created.equals(folder)) throw new IOException();
            boolean cleanup = true;
            try {
                Entry temp = info(resolver, created);
                if (!temp.matchesTemporary(partial)) {
                    cleanup = false;
                    throw new IOException();
                }
                int required = Document.FLAG_SUPPORTS_WRITE | Document.FLAG_SUPPORTS_RENAME
                        | Document.FLAG_SUPPORTS_DELETE;
                if ((temp.flags & required) != required) throw new IOException();
                active(target);
                byte[] digest;
                try (OutputStream out = resolver.openOutputStream(created, "w")) {
                    if (out == null) throw new IOException();
                    digest = sourceDigest(target, input, out, expected, sha256);
                    out.flush();
                }
                if (!matches(resolver, target, created, expected, digest)) throw new IOException();
                if (find(resolver, target, folder, name, false) != null) {
                    throw new Conflict("File already exists");
                }
                if (!info(resolver, created).matchesTemporary(partial)) {
                    cleanup = false;
                    throw new IOException();
                }
                active(target);
                Uri published = DocumentsContract.renameDocument(resolver, created, name);
                if (published == null) throw new IOException();
                cleanup = false;
                if (!name.equals(info(resolver, published).name)) throw new Conflict("Check the saved filename");
                return "saved|Saved in ROMs folder";
            } finally {
                if (cleanup) {
                    try {
                        // The first query can fail transiently. Verify the file again before deletion.
                        Entry verified = info(resolver, created);
                        if (verified.matchesTemporary(partial)) {
                            DocumentsContract.deleteDocument(resolver, created);
                        }
                    } catch (Exception ignored) { /* A revoked provider may deny cleanup. */ }
                }
            }
        }
    }

    // Synchronous JNI entry point for the Rust filing worker, never the UI.
    // The durable selection ID prevents redirected jobs across process restarts.
    public static String copy(Context context, String path, long expected, String platform,
                              long selectionId, String sha256) {
        synchronized (FILES) {
            Target target = selected;
            if (target == null || target.id != selectionId) return "off|Folder selection changed";
            // The queue trims ASCII spaces when constructing the private path.
            if (platform != null) platform = platform.replaceAll("^ +| +$", "");
            if (Rules.group(Rules.key(platform)).isEmpty()) return "skipped|Unknown system";
            try {
                Context app = context.getApplicationContext();
                File file = source(app, path, expected, platform);
                ContentResolver resolver = app.getContentResolver();
                Uri folder = destination(resolver, target, platform);
                return write(resolver, target, folder, file, expected, sha256);
            } catch (Conflict conflict) {
                return "error|" + conflict.getMessage();
            } catch (SecurityException denied) {
                return "error|Check folder permission";
            } catch (Exception e) {
                return target != selected ? "off|Folder disconnected" : "error|Check storage and folder access";
            }
        }
    }
}
