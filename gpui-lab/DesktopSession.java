package dev.proteus.gpuilab;

/** Main-looper ownership. A connection and each of its watches have distinct
 * visit numbers. Cancellation of an old reader is not a device disconnect. */
final class DesktopSession {
    private long link, visit;
    boolean visible;
    boolean enabled;
    boolean started;

    void connected(long owner) {
        link = visit = owner;
    }

    void watching(long owner) {
        if (link != 0) visit = owner;
    }

    boolean lost(long owner) {
        if (link == 0 || (owner != link && owner != visit)) return false;
        link = visit = 0;
        return true;
    }

    boolean wanted() {
        return enabled && link != 0;
    }

    boolean canStart() {
        return visible && wanted() && !started;
    }
}
