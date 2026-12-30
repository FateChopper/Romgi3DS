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
    }
    static class Uri {
        String name;
        ByteArrayOutputStream data = new ByteArrayOutputStream();
        Uri(String name) { this.name = name; }
    }
    static class Entry {
        Uri uri;
        String name;
        int flags = 7;
        boolean directory;
        Entry(Uri uri) { this.uri = uri; name = uri.name; }
    }
    static class ContentResolver {
        Map<String, Uri> files = new HashMap<>();
        boolean corruptReadback;
        InputStream openInputStream(Uri uri) {
            byte[] data = uri.data.toByteArray();
            if (corruptReadback) data[0] ^= 1;
            return new ByteArrayInputStream(data);
        }
        OutputStream openOutputStream(Uri uri, String mode) {
            if (!uri.name.endsWith(".part")) throw new AssertionError("Overwriting published file");
            return uri.data;
        }
    }
    static class DocumentsContract {
        static Uri createDocument(ContentResolver r, Uri folder, String mime, String name) {
            Uri created = new Uri(name);
            if (r.files.putIfAbsent(name, created) != null) throw new AssertionError("Duplicate");
            return created;
        }
        static void deleteDocument(ContentResolver r, Uri uri) {
            if (!uri.name.endsWith(".part")) throw new AssertionError("Deleting published file");
            r.files.remove(uri.name);
        }
        static Uri renameDocument(ContentResolver r, Uri uri, String name) {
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
    static Entry info(ContentResolver r, Uri uri) { return new Entry(uri); }
    static Entry find(ContentResolver r, Target t, Uri folder, String name, boolean directory) {
        return r.files.containsKey(name) ? new Entry(r.files.get(name)) : null;
    }
JAVA
sed -n '/private static final class Conflict /,/private static void checkListing(/{ /checkListing(/!p; }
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
        System.out.println("PASS ROM exports: source checksum, readback, cleanup, retry, conflicts, legacy");
    }
}
JAVA
grep -Fq '(Landroid/content/Context;Ljava/lang/String;JLjava/lang/String;JLjava/lang/String;)Ljava/lang/String;' \
    src/android/folders.rs
java "$work/ExportTest.java" "$work"
