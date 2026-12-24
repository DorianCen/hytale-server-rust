package com.hypixel.hytale.tools.golden;

import java.util.ArrayDeque;
import java.util.Deque;

/**
 * Minimal JSON writer used by the Phase-2 dumps.
 *
 * <p>Objects are pretty-printed, arrays are written compactly on a single
 * line. Compared to Gson's pretty printer this keeps the bulk arrays (the
 * 512x512 climate table / fade map and the rasterised mask) small enough
 * for the golden files to stay in the low megabytes.
 */
final class JsonWriter {
    private final StringBuilder out = new StringBuilder(1 << 20);
    private final Deque<Boolean> hasMembers = new ArrayDeque<>();
    private int depth;
    /** True when the next value closes a name() member position. */
    private boolean expectValue;

    JsonWriter() {
        hasMembers.push(Boolean.FALSE);
    }

    JsonWriter beginObject() {
        openChild();
        out.append('{');
        depth++;
        hasMembers.push(Boolean.FALSE);
        return this;
    }

    JsonWriter beginArray() {
        openChild();
        out.append('[');
        depth++;
        hasMembers.push(Boolean.FALSE);
        return this;
    }

    JsonWriter endArray() {
        depth--;
        hasMembers.pop();
        out.append('\n').append("  ".repeat(depth)).append(']');
        return this;
    }

    JsonWriter endObject() {
        depth--;
        hasMembers.pop();
        out.append('\n').append("  ".repeat(depth)).append('}');
        return this;
    }

    JsonWriter name(String name) {
        final boolean has = hasMembers.pop();
        if (has) {
            out.append(',');
        }
        hasMembers.push(Boolean.TRUE);
        out.append('\n').append("  ".repeat(depth));
        quote(name);
        out.append(": ");
        expectValue = true;
        return this;
    }

    /** Emits the element/member separator for a standalone value. */
    private void openChild() {
        if (expectValue) {
            expectValue = false;
            return;
        }
        final boolean has = hasMembers.pop();
        if (has) {
            out.append(',');
        }
        hasMembers.push(Boolean.TRUE);
    }

    JsonWriter value(String value) {
        openChild();
        expectValue = false;
        if (value == null) {
            out.append("null");
            return this;
        }
        quote(value);
        return this;
    }

    JsonWriter value(int value) {
        openChild();
        expectValue = false;
        out.append(value);
        return this;
    }

    JsonWriter value(long value) {
        openChild();
        expectValue = false;
        out.append(value);
        return this;
    }

    JsonWriter value(boolean value) {
        openChild();
        expectValue = false;
        out.append(value);
        return this;
    }

    /** Floating-point values are written as Java hex strings. */
    JsonWriter value(double value) {
        openChild();
        expectValue = false;
        quote(Double.toHexString(value));
        return this;
    }

    /** Writes a pre-formatted array (compact, single line). */
    JsonWriter rawArray(String content) {
        openChild();
        out.append('[').append(content).append(']');
        return this;
    }

    /** Writes a pre-formatted object (compact, single line). */
    JsonWriter rawObject(String content) {
        openChild();
        out.append(content);
        return this;
    }

    private void quote(String value) {
        out.append('"');
        for (int i = 0; i < value.length(); i++) {
            final char c = value.charAt(i);
            switch (c) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                default -> {
                    if (c < 0x20) {
                        out.append(String.format("\\u%04x", (int) c));
                    } else {
                        out.append(c);
                    }
                }
            }
        }
        out.append('"');
    }

    /** Quotes a string (used by the compact description helpers). */
    static String quoteString(String value) {
        final StringBuilder sb = new StringBuilder(value.length() + 2);
        sb.append('"');
        for (int i = 0; i < value.length(); i++) {
            final char c = value.charAt(i);
            switch (c) {
                case '"' -> sb.append("\\\"");
                case '\\' -> sb.append("\\\\");
                case '\n' -> sb.append("\\n");
                case '\r' -> sb.append("\\r");
                case '\t' -> sb.append("\\t");
                default -> sb.append(c);
            }
        }
        sb.append('"');
        return sb.toString();
    }

    @Override
    public String toString() {
        return out.toString() + "\n";
    }
}
