package dev.proteus.gpuilab;

/** Main-looper ownership. A connection and each of its watches have distinct
 * visit numbers. Cancellation of an old reader is not a device disconnect. */
final class DesktopSession {
    private long link, visit;
    boolean visible;
    boolean enabled;
    boolean started;

    // Phase values are the numeric JNI contract with src/progress.rs.
    private static final int IDLE = 0, THINKING = 1, TOOLS = 2, WRITING = 3,
            APPROVAL = 4, INPUT = 5, DESKTOP = 6;
    private long ticket, since, output = -1;
    private int phase, tools, queued, context = -1;
    private boolean stopping, failed;

    private void clearRun() {
        ticket = since = 0;
        phase = IDLE;
        tools = queued = 0;
        context = -1;
        output = -1;
        stopping = failed = false;
    }

    void connected(long owner) {
        link = visit = owner;
        clearRun();
    }

    void watching(long owner) {
        if (link == 0) return;
        visit = owner;
        clearRun();
    }

    boolean lost(long owner) {
        if (link == 0 || (owner != link && owner != visit)) return false;
        link = visit = 0;
        clearRun();
        return true;
    }

    boolean wanted() {
        return enabled && link != 0;
    }

    boolean canStart() {
        return visible && wanted() && !started;
    }

    boolean update(long owner, long next, int status, int active, int queue,
                   int percent, long tokens, long now) {
        if (link == 0 || visit != owner) return false;
        if (ticket != next) {
            clearRun();
            ticket = next;
            since = now;
        }
        phase = status;
        tools = active;
        queued = queue;
        context = percent;
        output = tokens;
        return true;
    }

    long ticket() { return ticket; }
    long age(long now) { return ticket == 0 ? 0 : Math.max(0, now - since); }
    boolean canCancel() { return wanted() && started && ticket != 0 && !stopping; }

    boolean requestCancel(long action) {
        if (action != ticket || !canCancel()) return false;
        stopping = true;
        return true;
    }

    boolean cancelFailed(long action) {
        if (ticket != action || !stopping) return false;
        failed = true;
        return true;
    }

    String title() {
        if (failed) return "Остановка не подтверждена";
        if (stopping) return "Останавливаю…";
        switch (phase) {
            case THINKING: return "Думаю";
            case TOOLS: return "Выполняю инструменты";
            case WRITING: return "Пишу ответ";
            case APPROVAL: return "Нужно подтверждение";
            case INPUT: return "Жду вашего ответа";
            case DESKTOP: return "Нужен ответ на компьютере";
            default: return "Связь с компьютером";
        }
    }

    String detail() {
        if (failed) return "Проверьте состояние в чате";
        if (phase == IDLE) return "Proteus поддерживает соединение в фоне";
        StringBuilder text = new StringBuilder();
        if (tools > 0) append(text, "Активных инструментов: " + tools);
        if (queued > 0) append(text, "В очереди: " + queued);
        if (context >= 0) append(text, "Контекст: " + context + "%");
        if (output >= 0) append(text, "Выход: " + output + " ток.");
        return text.length() > 0 ? text.toString() : "Открыть текущий чат";
    }

    private static void append(StringBuilder text, String part) {
        if (text.length() > 0) text.append(" · ");
        text.append(part);
    }
}
