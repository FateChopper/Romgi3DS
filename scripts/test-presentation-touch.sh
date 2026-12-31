#!/usr/bin/env bash
# Exercise the production listener offline with synthetic events and a JNI spy.
# Requires a JDK (11+). No emulator, Android SDK or native library required.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT

cat >"$work/TouchTest.java" <<'JAVA'
class TouchTest {
    static class MotionEvent {
        static final int ACTION_DOWN = 0, ACTION_UP = 1, ACTION_MOVE = 2,
                ACTION_CANCEL = 3, ACTION_POINTER_DOWN = 5;
        static final int FLAG_WINDOW_IS_OBSCURED = 1, FLAG_WINDOW_IS_PARTIALLY_OBSCURED = 2;
        final int action, flags;
        MotionEvent(int action, int flags) { this.action = action; this.flags = flags; }
        int getActionMasked() { return action; }
        int getFlags() { return flags; }
        float getX() { return action == ACTION_UP ? 65 : 64; }
        float getY() { return action == ACTION_UP ? 114 : 96; }
        long getDownTime() { return 12345; }
    }

    interface Listener { boolean onTouch(TouchTest view, MotionEvent event); }
    Listener listener;
    void setOnTouchListener(Listener l) { listener = l; }
    boolean tracking, attached = true;
    float downX, downY;
    final long token = 7;
    int calls;
    void gesture(long t, float x, float y, float endX, float endY, long time) {
        if (t != 7 || x != 64 || y != 96 || endX != 65 || endY != 114 || time != 12345)
            throw new AssertionError("Unexpected gesture arguments");
        calls++;
    }

    TouchTest() {
        TouchTest view = this;
JAVA
# Compile the listener verbatim. Missing or changed wiring must fail the test.
sed -n '/view\.setOnTouchListener(/,/^[[:space:]]*});/p' android/PanelPresentation.java >>"$work/TouchTest.java"
cat >>"$work/TouchTest.java" <<'JAVA'
    }

    void check(String name, int expected, int downFlags, int middle, int middleFlags, int upFlags) {
        calls = 0;
        for (MotionEvent e : new MotionEvent[] {
                new MotionEvent(MotionEvent.ACTION_DOWN, downFlags),
                new MotionEvent(middle, middleFlags),
                new MotionEvent(MotionEvent.ACTION_UP, upFlags) }) {
            if (!listener.onTouch(this, e)) throw new AssertionError(name + " not consumed");
        }
        if (calls != expected)
            throw new AssertionError(name + " expected " + expected + " gestures, got " + calls);
        System.out.println("PASS " + name);
    }

    public static void main(String[] args) {
        TouchTest test = new TouchTest();
        int move = MotionEvent.ACTION_MOVE;
        int covered = MotionEvent.FLAG_WINDOW_IS_OBSCURED;
        int partial = MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED;
        test.check("clear tap", 1, 0, move, 0, 0);
        test.check("clear down, obscured move, clear up", 0, 0, move, covered, 0);
        test.check("next clear tap", 1, 0, move, 0, 0);
        test.check("obscured down", 0, covered, move, 0, 0);
        test.check("obscured up", 0, 0, move, 0, covered);
        test.check("combined flags", 0, 0, move, covered | partial, 0);
        test.check("partial coverage elsewhere", 1, partial, move, partial, partial);
        test.check("cancel", 0, 0, MotionEvent.ACTION_CANCEL, 0, 0);
        test.check("second pointer", 0, 0, MotionEvent.ACTION_POINTER_DOWN, 0, 0);
        test.attached = false;
        test.check("detached", 0, 0, move, 0, 0);
    }
}
JAVA
java "$work/TouchTest.java"
