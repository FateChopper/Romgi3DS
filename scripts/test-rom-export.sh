#!/usr/bin/env bash
# Run the production ROM folder writer against an in-memory provider (JDK 11+).
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cat >"$work/ExportTest.java" <<'JAVA'
import java.io.*;
import java.nio.file.*;
import java.security.MessageDigest;
import java.util.*;

class ExportTest {
    static class Document {
        static final int FLAG_SUPPORTS_WRITE = 1, FLAG_SUPPORTS_RENAME = 2, FLAG_SUPPORTS_DELETE = 4;
        static final String MIME_TYPE_DIR = "vnd.android.document/directory";
    }
    static class Uri {
        String name;
        ByteArrayOutputStream data = new ByteArrayOutputStream();
        Uri(String name) { this.name = name; }
    }
    static final String[] COLUMNS = {"id", "name", "mime", "flags"};
    static class Cursor implements AutoCloseable {
        final Uri uri;
        final String mime;
        Cursor(Uri uri, String mime) { this.uri = uri; this.mime = mime; }
        public void close() {}
        boolean moveToFirst() { return true; }
        boolean moveToNext() { return false; }
        String getString(int i) { return i == 2 ? mime : uri.name; }
        int getInt(int i) { return 7; }
    }
    enum Fault { NONE, FIRST_QUERY, DENIED_RECHECK, EXISTING, PARENT, COLLISION,
        MIME_RECHECK, WRONG_INITIAL_TYPE, CHANGED_TYPE }
    static class ContentResolver {
        Map<String, Uri> files = new HashMap<>();
        boolean corruptReadback;
        Fault fault = Fault.NONE;
        String unexpectedType;
        int queries;
        Cursor query(Uri uri, String[] columns, String selection, String[] args, String order) throws IOException {
            if (fault == Fault.PARENT) throw new AssertionError("Accepted parent as temporary file");
            queries++;
            if (fault == Fault.WRONG_INITIAL_TYPE || fault == Fault.CHANGED_TYPE) {
                if (queries == (fault == Fault.WRONG_INITIAL_TYPE ? 1 : 2))
                    return new Cursor(uri, unexpectedType);
            } else if (fault != Fault.NONE && queries == 1) throw new IOException();
            if (fault == Fault.DENIED_RECHECK) throw new SecurityException();
            if (fault == Fault.MIME_RECHECK) return new Cursor(uri, unexpectedType);
            return new Cursor(uri, uri.name.endsWith(".part") ? "application/octet-stream" : "application/zip");
        }
        InputStream openInputStream(Uri uri) {
            byte[] data = uri.data.toByteArray();
            if (corruptReadback) data[0] ^= 1;
            return new ByteArrayInputStream(data);
        }
        OutputStream openOutputStream(Uri uri, String mode) {
            if (fault == Fault.WRONG_INITIAL_TYPE) throw new AssertionError("Wrote to wrong type");
            if (!uri.name.endsWith(".part")) throw new AssertionError("Overwriting published file");
            return uri.data;
        }
    }
    static class DocumentsContract {
        static Uri buildDocumentUriUsingTree(Uri uri, String id) {
            if (!uri.name.equals(id)) throw new AssertionError("Wrong document ID");
            return uri;
        }
        static Uri createDocument(ContentResolver r, Uri folder, String mime, String name) {
            if (!"application/octet-stream".equals(mime)) throw new AssertionError("Wrong requested type");
            if (r.fault == Fault.COLLISION) throw new AssertionError("Reused temporary name");
            if (r.fault == Fault.PARENT) return folder;
            if (r.fault == Fault.EXISTING) return r.files.get("other.part");
            Uri created = new Uri(name);
            if (r.files.putIfAbsent(name, created) != null) throw new AssertionError("Duplicate");
            return created;
        }
        static void deleteDocument(ContentResolver r, Uri uri) {
            if (r.fault != Fault.NONE && r.fault != Fault.FIRST_QUERY)
                throw new AssertionError("Unsafe cleanup " + r.fault);
            if (!uri.name.endsWith(".part")) throw new AssertionError("Deleting published file");
            r.files.remove(uri.name);
        }
        static Uri renameDocument(ContentResolver r, Uri uri, String name) {
            if (r.fault == Fault.CHANGED_TYPE) throw new AssertionError("Published changed type");
            if (r.files.containsKey(name)) throw new AssertionError("Overwriting existing file");
            r.files.remove(uri.name);
            uri.name = name;
            r.files.put(name, uri);
            return uri;
        }
    }
    static class Target { long id = 42; }
    static final Object FILES = new Object();
    static class Rules {
        static String key(String platform) { return platform; }
        static String group(String key) { return key; }
    }
    static class Context {
        ContentResolver resolver;
        Context(ContentResolver resolver) { this.resolver = resolver; }
        Context getApplicationContext() { return this; }
        ContentResolver getContentResolver() { return resolver; }
    }
    static File source(Context app, String path, long expected, String platform) { return new File(path); }
    static Uri destination(ContentResolver r, Target t, String platform) { return new Uri(platform); }
    static final Target selected = new Target();
    static Entry find(ContentResolver r, Target t, Uri folder, String name, boolean directory) throws IOException {
        Uri uri = r.files.get(name);
        if (r.fault == Fault.COLLISION && name.endsWith(".part")) uri = new Uri(name);
        return uri == null ? null : new Entry(uri, new Cursor(uri, "application/zip"));
    }
JAVA
sed -n '/private static final class Entry /,/private static void checkListing(/{ /checkListing(/!p; }
        /private static byte\[\] stream(/,/^    public static String copy(/p;
        /^    public static String copy(/,/^    }$/ { /public static String copy(/!p; }' \
        android/RomFolders.java >>"$work/ExportTest.java"
cat >>"$work/ExportTest.java" <<'JAVA'
    static final String HASH = "bef57ec7f53a6d40beb640a780a639c83bc29ac8a9816f1fc6c5c6dcd93c4721";
    static void attempt(ContentResolver r, File file, String hash, boolean success) throws Exception {
        byte[] before = Files.readAllBytes(file.toPath());
        String result = copy(new Context(r), file.getPath(), 6, "switch", selected.id, hash);
        if (!result.startsWith(success ? "saved|" : "error|"))
            throw new AssertionError("Unexpected copy result " + result);
        if (!Arrays.equals(before, Files.readAllBytes(file.toPath())))
            throw new AssertionError("Private file changed");
        if (r.files.keySet().stream().anyMatch(name -> name.endsWith(".part")))
            throw new AssertionError("Leaked partial");
    }
    static void check(ContentResolver r, File file, String expected) throws Exception {
        if (expected == null ? !r.files.isEmpty()
                : r.files.size() != 1 || !expected.equals(r.files.get(file.getName()).data.toString("UTF-8")))
            throw new AssertionError("Wrong published content");
    }
    public static void main(String[] args) throws Exception {
        File file = new File(args[0], "package.zip");
        ContentResolver r = new ContentResolver();
        Files.writeString(file.toPath(), "abcdex");
        attempt(r, file, HASH, false);
        check(r, file, null);
        Files.writeString(file.toPath(), "abcdef");
        r.fault = Fault.FIRST_QUERY;
        r.queries = 0;
        attempt(r, file, HASH, false);
        check(r, file, null);
        r.fault = Fault.NONE;
        for (Fault fault : new Fault[]{Fault.DENIED_RECHECK, Fault.EXISTING, Fault.PARENT, Fault.COLLISION}) {
            ContentResolver test = new ContentResolver();
            test.fault = fault;
            Uri other = new Uri("other.part");
            test.files.put(other.name, other);
            String result = copy(new Context(test), file.getPath(), 6, "switch", selected.id, HASH);
            if (!result.equals("error|Check storage and folder access") || test.files.get(other.name) != other
                    || other.data.size() != 0 || !Files.readString(file.toPath()).equals("abcdef"))
                throw new AssertionError("Unsafe recovery " + fault + " " + result);
        }
        for (String mime : new String[]{null, "", " \t ", "\u00a0", Document.MIME_TYPE_DIR,
                "\u2003" + Document.MIME_TYPE_DIR + "\u2003", Document.MIME_TYPE_DIR.toUpperCase(Locale.ROOT),
                "bad", "text/plain", "application/octet-stream "}) {
            verifyTypeFailure(file, Fault.MIME_RECHECK, mime, 2);
        }
        verifyTypeFailure(file, Fault.WRONG_INITIAL_TYPE, "text/plain", 1);
        verifyTypeFailure(file, Fault.CHANGED_TYPE, "application/zip", 2);
        r.corruptReadback = true;
        attempt(r, file, HASH, false);
        check(r, file, null);
        r.corruptReadback = false;
        attempt(r, file, HASH, true);
        attempt(r, file, HASH, true);
        Files.writeString(file.toPath(), "abcdex");
        attempt(r, file, HASH, false);
        check(r, file, "abcdef");
        ContentResolver legacy = new ContentResolver();
        attempt(legacy, file, null, true);
        attempt(legacy, file, null, true);
        // Existing provider bytes and source match one another but not the job.
        attempt(legacy, file, HASH, false);
        Files.writeString(file.toPath(), "abcdef");
        attempt(legacy, file, HASH, false);
        check(legacy, file, "abcdex");
        System.out.println("PASS ROM exports: source checksum, readback, metadata recovery, MIME checks, safe cleanup, retry, conflicts, legacy");
    }
    static void verifyTypeFailure(File file, Fault fault, String mime, int expectedQueries) throws Exception {
        ContentResolver test = new ContentResolver();
        test.fault = fault;
        test.unexpectedType = mime;
        String result = copy(new Context(test), file.getPath(), 6, "switch", selected.id, HASH);
        if (!result.equals("error|Check storage and folder access") || test.queries != expectedQueries
                || test.files.size() != 1 || !test.files.keySet().iterator().next().endsWith(".part")
                || !Files.readString(file.toPath()).equals("abcdef"))
            throw new AssertionError("Unsafe metadata recovery " + fault + " " + mime);
    }
}
JAVA
grep -Fq '(Landroid/content/Context;Ljava/lang/String;JLjava/lang/String;JLjava/lang/String;)Ljava/lang/String;' \
    src/android/folders.rs
java "$work/ExportTest.java" "$work"
