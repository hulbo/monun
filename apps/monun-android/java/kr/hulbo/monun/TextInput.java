package kr.hulbo.monun;

import android.app.Activity;
import android.app.Application;
import android.app.NativeActivity;
import android.content.Context;
import android.content.res.Configuration;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.util.Log;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import java.lang.reflect.Field;
import java.util.Map;

/**
 * An input method's text for Monun's NativeActivity. The activity's own view has no
 * InputConnection, so an input method got the keys but could compose nothing: with Korean chosen
 * (Ctrl+Space on a DeX keyboard), letters still came as English, and a phone's keyboard typed no
 * Korean either.
 *
 * <p>This view, 1×1 px in the activity's content (whose surface the app draws; views draw
 * nothing), holds the focus. While egui takes text ({@link #edit}: a text field focused, or the
 * grid with a keyboard attached, typing into the selected cell) it is a text editor and gives the
 * input method a connection; what the input method composes, commits and
 * deletes is queued for the app ({@link #take}), which a thread of the app waits for
 * ({@link #waitForText}). Keys the input method lets through still reach the app as keys.
 *
 * <p>The connection's text is the field's around the caret, as egui last gave it ({@link #sync}),
 * so an input method that edits what it committed (a keyboard undoing its correction on
 * Backspace) edits the app's text. Changes the app made itself (a key let through, a click) are
 * told to the input method as an EditText tells them.
 */
public final class TextInput extends View {
    private static final String TAG = "monun";
    private static final Handler MAIN = new Handler(Looper.getMainLooper());
    /** Guards the queue and the counts. */
    private static final Object LOCK = new Object();
    /** Events for the app, each a kind letter and its text, separated by NULs. */
    private static final StringBuilder queue = new StringBuilder();
    private static boolean signalled;
    /** Events queued so far, and how many of them the app had taken at its last {@link #take}. */
    private static long posted;
    private static long taken;

    // The rest is the main thread's.
    private static TextInput view;
    private static boolean wantEdit;
    private static boolean wantSecret;
    private static boolean wantKeyboard;
    private boolean editing;
    private boolean secret;
    /** The field's text around the caret, the composition in it; the connection edits it. */
    private final Editable text = Editable.Factory.getInstance().newEditable("");
    /** What the input method is composing, given to the app as a pre-edit. */
    private String composing = "";
    /** Batch edits open: the selection is told as the outermost ends. */
    private int batch;

    private TextInput(Context context) {
        super(context);
        setFocusable(true);
        setFocusableInTouchMode(true);
    }

    /**
     * Puts the view into the app's activity, now (found through ActivityThread, which the SDK
     * doesn't list) and whenever the activity resumes.
     */
    public static void start(Application app) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                Activity activity = current();
                if (activity != null) {
                    attach(activity);
                }
                app.registerActivityLifecycleCallbacks(new Lifecycle());
            }
        });
    }

    /**
     * Makes the view a text editor (egui takes text) or not; {@code secret} for a password.
     * {@code keyboard}: a text field, for which the on-screen keyboard shows; otherwise the grid
     * with a cell selected, which takes text only from a keyboard attached (typing into a cell, as
     * on a PC), so a tap on a cell brings up no on-screen keys. Every call starts the input method
     * afresh: a composition in progress ends.
     */
    public static void edit(final boolean on, final boolean secret, final boolean keyboard) {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                wantEdit = on;
                wantSecret = secret;
                wantKeyboard = keyboard;
                if (view != null) {
                    view.restart();
                }
            }
        });
    }

    /**
     * The cell's editor opened over the grid (typing into the cell, F2, a double tap): with the
     * grid already taking text (a keyboard attached), the input method goes on as it was, what it
     * composes and the keys typed meanwhile too, rather than start afresh (a keyboard restarting
     * drops the keys typed while it does). Otherwise it starts as for any text field.
     */
    public static void handOver() {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                wantEdit = true;
                wantSecret = false;
                wantKeyboard = true;
                if (view != null && !view.editing) {
                    view.restart();
                }
            }
        });
    }

    /**
     * The app took the composition as it was (a key the input method let through, a click came
     * while it composed): the input method starts afresh rather than go on composing it where the
     * caret no longer is.
     */
    public static void finish() {
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                if (view != null && view.editing) {
                    view.composing = "";
                    BaseInputConnection.removeComposingSpans(view.text);
                    InputMethodManager imm = view.imm();
                    if (imm != null) {
                        imm.restartInput(view);
                    }
                }
            }
        });
    }

    /**
     * The focused field's committed text around the caret and its selection (UTF-16 offsets into
     * it), as egui has it after the events taken last. Ignored while the input method has sent
     * more since, or is composing: its own edits are already in the connection's text.
     */
    public static void sync(final String field, final int start, final int end) {
        final long seen;
        synchronized (LOCK) {
            seen = taken;
        }
        MAIN.post(new Runnable() {
            @Override
            public void run() {
                if (view != null) {
                    view.settle(field, start, end, seen);
                }
            }
        });
    }

    /**
     * The events queued since the last call, or {@code null}: each a kind letter and its text,
     * separated by NULs. {@code p} a pre-edit, {@code c} a commit, {@code d} "before,after"
     * characters to delete around the caret (or the selection), {@code m} characters to move the
     * caret by.
     */
    public static String take() {
        synchronized (LOCK) {
            taken = posted;
            if (queue.length() == 0) {
                return null;
            }
            String events = queue.toString();
            queue.setLength(0);
            return events;
        }
    }

    /** Waits until events are queued (the app's thread that wakes the app for them). */
    public static void waitForText() throws InterruptedException {
        synchronized (LOCK) {
            while (!signalled) {
                LOCK.wait();
            }
            signalled = false;
        }
    }

    private static void post(char kind, String event) {
        synchronized (LOCK) {
            if (queue.length() > 0) {
                queue.append('\0');
            }
            queue.append(kind).append(event);
            posted++;
            signalled = true;
            LOCK.notifyAll();
        }
    }

    /** The app's NativeActivity among the activities the main thread knows. */
    private static Activity current() {
        try {
            Class<?> threads = Class.forName("android.app.ActivityThread");
            Object thread = threads.getMethod("currentActivityThread").invoke(null);
            Field records = threads.getDeclaredField("mActivities");
            records.setAccessible(true);
            Object map = records.get(thread);
            if (!(map instanceof Map)) {
                return null;
            }
            for (Object record : ((Map<?, ?>) map).values()) {
                Field field = record.getClass().getDeclaredField("activity");
                field.setAccessible(true);
                Object activity = field.get(record);
                if (activity instanceof NativeActivity) {
                    return (Activity) activity;
                }
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            Log.w(TAG, "text input: finding the activity: " + e);
        }
        return null;
    }

    private static void attach(Activity activity) {
        if (view != null && view.getContext() == activity && view.getParent() != null) {
            return;
        }
        if (view != null) {
            ViewParent parent = view.getParent();
            if (parent instanceof ViewGroup) {
                ((ViewGroup) parent).removeView(view);
            }
        }
        view = new TextInput(activity);
        activity.addContentView(view, new ViewGroup.LayoutParams(1, 1));
        view.requestFocus();
        view.restart();
        Log.i(TAG, "text input: ready");
    }

    private InputMethodManager imm() {
        return (InputMethodManager) getContext().getSystemService(Context.INPUT_METHOD_SERVICE);
    }

    /** Whether a keyboard is attached (DeX's, a Bluetooth one), its keys not hidden. */
    private boolean keys() {
        Configuration c = getResources().getConfiguration();
        return c.keyboard != Configuration.KEYBOARD_NOKEYS
                && c.keyboard != Configuration.KEYBOARD_UNDEFINED
                && c.hardKeyboardHidden != Configuration.HARDKEYBOARDHIDDEN_YES;
    }

    /** A keyboard attached or taken away: the grid takes text or not (see {@link #edit}). */
    @Override
    protected void onConfigurationChanged(Configuration config) {
        super.onConfigurationChanged(config);
        if (wantEdit && !wantKeyboard && editing != keys()) {
            restart();
        }
    }

    /** Takes up what egui asked for last, starting the input method afresh. */
    private void restart() {
        editing = wantEdit && (wantKeyboard || keys());
        secret = wantSecret;
        // A composition ends with the field it was for, not in the next one.
        composing = "";
        batch = 0;
        text.clear();
        BaseInputConnection.removeComposingSpans(text);
        if (editing && !hasFocus()) {
            requestFocus();
        }
        InputMethodManager imm = imm();
        if (imm == null) {
            return;
        }
        imm.restartInput(this);
        if (editing && wantKeyboard) {
            // As an EditText tapped asks: with a keyboard attached (DeX) the input method still
            // keeps its on-screen keys hidden unless the system's setting shows them.
            imm.showSoftInput(this, 0);
        } else {
            // No field, or the grid, which takes a keyboard's typing only: the on-screen keys a
            // field brought up go (the input method still composes what the keyboard types).
            imm.hideSoftInputFromWindow(getWindowToken(), 0);
        }
    }

    /** Takes the field's text from egui (see {@link #sync}) when nothing of the input method's is on its way. */
    private void settle(String field, int start, int end, long seen) {
        synchronized (LOCK) {
            if (seen != posted) {
                return;
            }
        }
        if (!editing || batch > 0 || !composing.isEmpty()) {
            return;
        }
        int length = field.length();
        start = Math.max(0, Math.min(start, length));
        end = Math.max(start, Math.min(end, length));
        if (field.contentEquals(text) && Selection.getSelectionStart(text) == start && Selection.getSelectionEnd(text) == end) {
            return;
        }
        text.replace(0, text.length(), field);
        BaseInputConnection.removeComposingSpans(text);
        Selection.setSelection(text, start, end);
        InputMethodManager imm = imm();
        if (imm != null) {
            imm.updateSelection(this, start, end, -1, -1);
        }
    }

    /** Tells the input method where the selection and the composition are now, as an EditText does. */
    private void report() {
        if (batch > 0) {
            return;
        }
        InputMethodManager imm = imm();
        if (imm != null) {
            imm.updateSelection(
                    this,
                    Selection.getSelectionStart(text),
                    Selection.getSelectionEnd(text),
                    BaseInputConnection.getComposingSpanStart(text),
                    BaseInputConnection.getComposingSpanEnd(text));
        }
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return editing;
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo info) {
        if (!editing) {
            return null;
        }
        info.inputType = InputType.TYPE_CLASS_TEXT
                | (secret
                        ? InputType.TYPE_TEXT_VARIATION_PASSWORD
                        : InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        // Enter is a key for the app (a new line, or the cell's), never a "done" button.
        info.imeOptions = EditorInfo.IME_ACTION_NONE
                | EditorInfo.IME_FLAG_NO_ENTER_ACTION
                | EditorInfo.IME_FLAG_NO_FULLSCREEN
                | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        composing = "";
        batch = 0;
        BaseInputConnection.removeComposingSpans(text);
        info.initialSelStart = Math.max(Selection.getSelectionStart(text), 0);
        info.initialSelEnd = Math.max(Selection.getSelectionEnd(text), 0);
        return new Connection(this);
    }

    /** Code points in {@code text[from, to)}, clamped to it. */
    private int codePoints(int from, int to) {
        from = Math.max(0, Math.min(from, text.length()));
        to = Math.max(from, Math.min(to, text.length()));
        return Character.codePointCount(text, from, to);
    }

    /** The input method's edits, given to the app as they are made to the connection's text. */
    private final class Connection extends BaseInputConnection {
        Connection(View target) {
            super(target, true);
        }

        @Override
        public Editable getEditable() {
            return text;
        }

        @Override
        public boolean beginBatchEdit() {
            batch++;
            return true;
        }

        @Override
        public boolean endBatchEdit() {
            if (batch > 0) {
                batch--;
            }
            report();
            return batch > 0;
        }

        @Override
        public boolean setComposingText(CharSequence chars, int newCursorPosition) {
            composing = chars.toString();
            post('p', composing);
            boolean done = super.setComposingText(chars, newCursorPosition);
            report();
            return done;
        }

        @Override
        public boolean commitText(CharSequence chars, int newCursorPosition) {
            composing = "";
            post('c', chars.toString());
            boolean done = super.commitText(chars, newCursorPosition);
            report();
            return done;
        }

        @Override
        public boolean finishComposingText() {
            if (!composing.isEmpty()) {
                post('c', composing);
                composing = "";
            }
            boolean done = super.finishComposingText();
            report();
            return done;
        }

        @Override
        public boolean setComposingRegion(int start, int end) {
            // Text already committed becomes the composition again (a word taken up to be
            // corrected): the app takes it out around the caret and composes it anew.
            int from = Math.max(0, Math.min(Math.min(start, end), text.length()));
            int to = Math.max(from, Math.min(Math.max(start, end), text.length()));
            int caret = Selection.getSelectionEnd(text);
            if (composing.isEmpty() && from < to && from <= caret && caret <= to) {
                composing = text.subSequence(from, to).toString();
                post('d', codePoints(from, caret) + "," + codePoints(caret, to));
                post('p', composing);
            }
            boolean done = super.setComposingRegion(start, end);
            report();
            return done;
        }

        @Override
        public boolean deleteSurroundingText(int beforeLength, int afterLength) {
            // Around the selection and the composition, as BaseInputConnection deletes.
            int a = Math.min(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
            int b = Math.max(Selection.getSelectionStart(text), Selection.getSelectionEnd(text));
            int ca = getComposingSpanStart(text);
            int cb = getComposingSpanEnd(text);
            if (ca >= 0 && cb >= 0) {
                a = Math.min(a, Math.min(ca, cb));
                b = Math.max(b, Math.max(ca, cb));
            }
            int before = codePoints(a - Math.max(beforeLength, 0), a) + Math.max(0, Math.max(beforeLength, 0) - a);
            int after = codePoints(b, b + Math.max(afterLength, 0));
            if (before > 0 || after > 0) {
                post('d', before + "," + after);
            }
            boolean done = super.deleteSurroundingText(beforeLength, afterLength);
            report();
            return done;
        }

        @Override
        public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
            if (beforeLength > 0 || afterLength > 0) {
                post('d', Math.max(beforeLength, 0) + "," + Math.max(afterLength, 0));
            }
            boolean done = super.deleteSurroundingTextInCodePoints(beforeLength, afterLength);
            report();
            return done;
        }

        @Override
        public boolean setSelection(int start, int end) {
            // The input method moving the caret (a keyboard's space bar dragged): as many steps
            // for the app. A selection made by the input method is not followed.
            int caret = Selection.getSelectionEnd(text);
            if (composing.isEmpty() && start == end && start >= 0 && start <= text.length()
                    && Selection.getSelectionStart(text) == caret && start != caret) {
                int steps = start > caret ? codePoints(caret, start) : -codePoints(start, caret);
                post('m', Integer.toString(steps));
            }
            boolean done = super.setSelection(start, end);
            report();
            return done;
        }
    }

    /** Puts the view back into the activity as it resumes (once more, if it was recreated). */
    private static final class Lifecycle implements Application.ActivityLifecycleCallbacks {
        @Override
        public void onActivityResumed(Activity activity) {
            if (activity instanceof NativeActivity) {
                attach(activity);
            }
        }

        @Override
        public void onActivityCreated(Activity activity, Bundle state) {}

        @Override
        public void onActivityStarted(Activity activity) {}

        @Override
        public void onActivityPaused(Activity activity) {}

        @Override
        public void onActivityStopped(Activity activity) {}

        @Override
        public void onActivitySaveInstanceState(Activity activity, Bundle state) {}

        @Override
        public void onActivityDestroyed(Activity activity) {}
    }
}
