package dev.gpui.mobile;

import android.icu.text.BreakIterator;
import android.text.Editable;
import android.text.Selection;
import android.text.TextWatcher;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputConnectionWrapper;
import android.view.inputmethod.InputMethodManager;
import android.view.inputmethod.TextAttribute;
import android.widget.EditText;

/** UI-looper mirror. EditText supplies the real surrounding-text queries,
 * composing spans, EditorInfo and hardware keyboard behavior. */
final class ImeInput extends EditText {
    private long token, session;
    private boolean active, syncing, picker;
    private int depth, oldLength, left, tail;
    private int anchor, head, markStart, markEnd;
    private Connection current;

    ImeInput(GpuiInputActivity activity) {
        super(activity);
        setSaveEnabled(false);
        setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS);
        addTextChangedListener(new TextWatcher() {
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {
                if (syncing) return;
                depth++;
                // Union of all edits in this batch: unchanged prefix and suffix.
                left = Math.min(left, start);
                tail = Math.min(tail, s.length() - start - count);
            }
            public void onTextChanged(CharSequence s, int start, int before, int count) {}
            public void afterTextChanged(Editable text) { if (!syncing) endEdit(); }
        });
    }

    private InputMethodManager imm() {
        return getContext().getSystemService(InputMethodManager.class);
    }

    private void retire() {
        if (current != null) {
            current.detach();
            current = null;
        }
    }

    @Override protected void onDetachedFromWindow() {
        active = false;
        retire();
        super.onDetachedFromWindow();
    }

    void activate(long next) {
        retire();
        session = next;
        active = true;
        depth = 0;
    }

    void deactivate(long next) {
        activate(next);
        active = false;
    }

    void resetComposition(long next) {
        activate(next);
        BaseInputConnection.removeComposingSpans(getText());
        markStart = markEnd = -1;
    }

    void sync(long id, String value, int a, int b, int start, int end, boolean picker) {
        retire();
        this.picker = picker;
        syncing = true;
        try {
            token = id;
            depth = 0;
            setText(value);
            Selection.setSelection(getText(), a, b);
            if (start >= 0 && start < end) {
                new BaseInputConnection(this, true) {
                    @Override public Editable getEditable() { return ImeInput.this.getText(); }
                }.setComposingRegion(start, end);
            }
            remember(a, b, start, end);
        } finally { syncing = false; }
        if (active) {
            imm().restartInput(this);
            imm().updateSelection(this, a, b, start, end);
        }
    }

    private void remember(int a, int b, int start, int end) {
        anchor = a;
        head = b;
        markStart = start;
        markEnd = end;
        oldLength = getText().length();
        left = tail = Integer.MAX_VALUE;
    }

    private static boolean split(CharSequence text, int i) {
        return i > 0 && i < text.length() && Character.isSurrogatePair(text.charAt(i-1), text.charAt(i));
    }

    private void endEdit() {
        if (depth > 0) depth--;
        if (depth != 0 || syncing || !active || token == 0) return;
        Editable text = getText();
        int a = getSelectionStart(), b = getSelectionEnd();
        if (a < 0 || b < 0) return;
        int start = BaseInputConnection.getComposingSpanStart(text);
        int end = BaseInputConnection.getComposingSpanEnd(text);
        int from = 0, to = 0;
        String change = "";
        if (left != Integer.MAX_VALUE) {
            from = left;
            to = oldLength - tail;
            change = text.subSequence(left, text.length() - tail).toString();
        } else if (a == anchor && b == head && start == markStart && end == markEnd) {
            return;
        }
        remember(a, b, start, end);
        // The locked dispatcher carries a string and preserves session ordering,
        // including draining edits before touch. Selection-only edits carry no text.
        String packet = "\001" + token + ":" + a + ":" + b + ":" + Math.max(0, start) + ":"
                + Math.max(0, end) + ":" + from + ":" + to + ":" + change;
        GpuiInputActivity.nativeIme(session, start >= 0 ? 0 : 1, packet, 0, 0);
        imm().updateSelection(this, a, b, start, end);
    }

    @Override protected void onSelectionChanged(int a, int b) {
        super.onSelectionChanged(a, b);
        if (depth == 0 && !syncing && active) endEdit();
    }

    // GPUI only sees the mirrored edits for keys consumed by EditText. Send
    // navigation through the same session queue, separate from pasted text.
    private boolean pickerKey(int code) {
        if (!picker || !active || token == 0 || depth != 0 || markStart < markEnd) return false;
        String action;
        switch (code) {
            case KeyEvent.KEYCODE_DPAD_UP: action = "up"; break;
            case KeyEvent.KEYCODE_DPAD_DOWN: action = "down"; break;
            case KeyEvent.KEYCODE_PAGE_UP: action = "pageup"; break;
            case KeyEvent.KEYCODE_PAGE_DOWN: action = "pagedown"; break;
            case KeyEvent.KEYCODE_ENTER:
            case KeyEvent.KEYCODE_NUMPAD_ENTER: action = "enter"; break;
            default: return false;
        }
        GpuiInputActivity.nativeIme(session, 1, "\001picker:" + token + ":" + action, 0, 0);
        return true;
    }

    @Override public boolean onKeyDown(int code, KeyEvent event) {
        if (!active || token == 0) return false;
        if (event.hasNoModifiers() && pickerKey(code)) return true;
        // Only physical keyboards opt into the desktop shortcut. Never
        // submit a composing region or a soft-keyboard newline as a message.
        if (!picker && depth == 0 && markStart >= markEnd && !event.isCanceled()
                && (code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER)
                && (event.getFlags() & KeyEvent.FLAG_SOFT_KEYBOARD) == 0
                && event.getDevice() != null && !event.getDevice().isVirtual()
                && (event.hasNoModifiers() || event.hasModifiers(KeyEvent.META_CTRL_ON))) {
            if (event.getRepeatCount() == 0) {
                String action = event.isCtrlPressed() ? "ctrl-enter" : "enter";
                GpuiInputActivity.nativeIme(session, 1, "\001hardware:" + token + ":" + action, 0, 0);
            }
            return true;
        }
        depth++;
        try { return super.onKeyDown(code, event); }
        finally { endEdit(); }
    }

    @Override public boolean onKeyPreIme(int code, KeyEvent event) {
        if (active && code == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) {
            GpuiInputActivity.nativeIme(session, 4, "", 0, 0);
        }
        return super.onKeyPreIme(code, event);
    }

    @Override public InputConnection onCreateInputConnection(EditorInfo info) {
        retire();
        InputConnection base = super.onCreateInputConnection(info);
        if (base == null || !active) return null;
        if (picker) {
            info.inputType &= ~android.text.InputType.TYPE_TEXT_FLAG_MULTI_LINE;
            info.imeOptions = (info.imeOptions & ~(EditorInfo.IME_MASK_ACTION | EditorInfo.IME_FLAG_NO_ENTER_ACTION))
                    | EditorInfo.IME_ACTION_SEARCH;
        }
        return current = new Connection(base);
    }

    private final class Connection extends InputConnectionWrapper {
        private boolean shift;
        Connection(InputConnection base) { super(base, true); }

        // Even inherited API-level-specific queries/commands must no longer
        // target this EditText when a different field takes over. In particular
        // Android may close the old connection *after* the new one is live.
        void detach() {
            while (depth > 0) {
                super.endBatchEdit();
                depth--;
            }
            setTarget(new BaseInputConnection(ImeInput.this, true) {
                @Override public Editable getEditable() { return null; }
            });
        }
        @Override public void closeConnection() {
            if (current != this) return;
            depth++;
            try { super.closeConnection(); }
            finally {
                depth = 1;
                endEdit();
                retire();
            }
        }
        @Override public CharSequence getTextBeforeCursor(int n, int flags) {
            if (!live() || n < 0) return null;
            int at = Math.min(getSelectionStart(), getSelectionEnd());
            if (split(getText(), at - n)) n--;
            return super.getTextBeforeCursor(n, flags);
        }
        @Override public CharSequence getTextAfterCursor(int n, int flags) {
            if (!live() || n < 0) return null;
            int at = Math.max(getSelectionStart(), getSelectionEnd());
            n = Math.min(n, getText().length() - at);
            if (split(getText(), at + n)) n--;
            return super.getTextAfterCursor(n, flags);
        }
        private boolean live() { return current == this && active && token != 0; }

        @Override public boolean beginBatchEdit() {
            if (!live()) return false;
            depth++;
            return super.beginBatchEdit();
        }
        @Override public boolean endBatchEdit() {
            if (!live() || depth == 0) return false;
            try { return super.endBatchEdit(); } finally { endEdit(); }
        }
        @Override public boolean setSelection(int a, int b) {
            Editable text = getText();
            if (!live() || a < 0 || b < 0 || a > text.length() || b > text.length()) return false;
            int x = split(text, a) ? a + (a < b ? -1 : 1) : a;
            int y = split(text, b) ? b + (b < a ? -1 : 1) : b;
            depth++;
            try {
                if (x != y) super.finishComposingText();
                return super.setSelection(x, y);
            } finally { endEdit(); }
        }
        @Override public boolean setComposingText(CharSequence text, int cursor) {
            if (!live()) return false;
            depth++;
            try { return super.setComposingText(text, cursor); } finally { endEdit(); }
        }
        @Override public boolean setComposingRegion(int a, int b) {
            if (!live()) return false;
            Editable text = getText();
            int l = Math.min(a, b), r = Math.max(a, b);
            if (split(text, l)) l += l == r ? 1 : -1;
            if (split(text, r)) r++;
            depth++;
            try { return super.setComposingRegion(l, r); } finally { endEdit(); }
        }
        @Override public boolean finishComposingText() {
            if (!live()) return false;
            depth++;
            try { return super.finishComposingText(); } finally { endEdit(); }
        }
        @Override public boolean commitText(CharSequence text, int cursor) {
            if (!live()) return false;
            depth++;
            try { return super.commitText(text, cursor); } finally { endEdit(); }
        }
        // InputConnectionWrapper delegates these newer overloads directly to
        // its target instead of going through the two-argument methods.
        @Override public boolean commitText(CharSequence text, int cursor, TextAttribute attrs) {
            return commitText(text, cursor);
        }
        @Override public boolean setComposingText(CharSequence text, int cursor, TextAttribute attrs) {
            return setComposingText(text, cursor);
        }
        @Override public boolean setComposingRegion(int a, int b, TextAttribute attrs) {
            return setComposingRegion(a, b);
        }
        @Override public boolean replaceText(int a, int b, CharSequence text, int cursor, TextAttribute attrs) {
            if (!live()) return false;
            depth++;
            try {
                return finishComposingText() && setSelection(a, b) && commitText(text, cursor);
            } finally { endEdit(); }
        }
        @Override public boolean deleteSurroundingText(int before, int after) {
            if (!live() || before < 0 || after < 0) return false;
            Editable text = getText();
            int l = Math.min(getSelectionStart(), getSelectionEnd());
            int r = Math.max(getSelectionStart(), getSelectionEnd());
            int m = BaseInputConnection.getComposingSpanStart(text);
            if (m >= 0) {
                l = Math.min(l, m);
                r = Math.max(r, BaseInputConnection.getComposingSpanEnd(text));
            }
            before = Math.min(before, l);
            after = Math.min(after, text.length() - r);
            if (split(text, l - before)) before++;
            if (split(text, r + after)) after++;
            depth++;
            try { return super.deleteSurroundingText(before, after); } finally { endEdit(); }
        }
        @Override public boolean deleteSurroundingTextInCodePoints(int before, int after) {
            if (!live() || before < 0 || after < 0) return false;
            depth++;
            try { return super.deleteSurroundingTextInCodePoints(before, after); } finally { endEdit(); }
        }
        // Key events target graphemes, unlike explicit surrounding-text edits
        // whose UTF-16 or code-point lengths belong to the keyboard protocol.
        private BreakIterator graphemes() {
            BreakIterator breaks = BreakIterator.getCharacterInstance(java.util.Locale.ROOT);
            breaks.setText(getText().toString());
            return breaks;
        }

        @Override public boolean sendKeyEvent(KeyEvent event) {
            if (!live()) return false;
            int key = event.getKeyCode();
            boolean down = event.getAction() == KeyEvent.ACTION_DOWN;
            if (down && event.hasNoModifiers() && pickerKey(key)) return true;
            if (key == KeyEvent.KEYCODE_SHIFT_LEFT || key == KeyEvent.KEYCODE_SHIFT_RIGHT) {
                shift = down;
                return true;
            }
            if (key == KeyEvent.KEYCODE_DPAD_LEFT || key == KeyEvent.KEYCODE_DPAD_RIGHT) {
                if (!down) return true;
                int a = getSelectionStart(), b = getSelectionEnd();
                boolean right = key == KeyEvent.KEYCODE_DPAD_RIGHT;
                boolean extend = shift || event.isShiftPressed();
                if (a < 0 || b < 0) return false;
                BreakIterator breaks = graphemes();
                boolean collapse = !extend && a != b;
                if (collapse) b = right ? Math.max(a, b) : Math.min(a, b);
                if (!collapse || !breaks.isBoundary(b)) {
                    int next = right ? breaks.following(b) : breaks.preceding(b);
                    if (next != BreakIterator.DONE) b = next;
                }
                return setSelection(extend ? a : b, b);
            }
            if (key == KeyEvent.KEYCODE_DEL || key == KeyEvent.KEYCODE_FORWARD_DEL) {
                if (!down) return true;
                depth++;
                try {
                    finishComposingText();
                    int left = Math.min(getSelectionStart(), getSelectionEnd());
                    int right = Math.max(getSelectionStart(), getSelectionEnd());
                    if (left < 0) return false;
                    BreakIterator breaks = graphemes();
                    boolean caret = left == right;
                    if (!breaks.isBoundary(left) || (caret && key == KeyEvent.KEYCODE_DEL)) {
                        left = breaks.preceding(left);
                    }
                    if (!breaks.isBoundary(right) || (caret && key == KeyEvent.KEYCODE_FORWARD_DEL)) {
                        right = breaks.following(right);
                    }
                    if (left == BreakIterator.DONE || right == BreakIterator.DONE) return true;
                    return setSelection(left, right) && commitText("", 1);
                } finally { endEdit(); }
            }
            if (key == KeyEvent.KEYCODE_ENTER) return !down || commitText("\n", 1);
            return super.sendKeyEvent(event);
        }
        @Override public boolean performEditorAction(int action) {
            if (!live()) return false;
            if (picker && (action == EditorInfo.IME_ACTION_SEARCH || action == EditorInfo.IME_ACTION_DONE)) {
                finishComposingText();
                return pickerKey(KeyEvent.KEYCODE_ENTER);
            }
            if (action != EditorInfo.IME_ACTION_DONE) return commitText("\n", 1);
            finishComposingText();
            GpuiInputActivity.nativeIme(session, 4, "", 0, 0);
            return true;
        }
    }
}
