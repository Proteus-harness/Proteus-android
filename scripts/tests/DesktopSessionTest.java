package dev.proteus.gpuilab;

/** Host-side checks: no Android SDK or running service required. */
public final class DesktopSessionTest {
    public static void main(String[] args) {
        DesktopSession s = new DesktopSession();
        s.visible = true;
        s.connected(1);
        assert !s.canStart(); // opt-in, even if completion permission exists
        s.enabled = true;
        assert s.canStart();
        s.started = true;
        s.visible = false;
        assert s.wanted() && !s.canStart();
        s.watching(2);
        s.watching(3);
        assert !s.lost(2) && s.wanted(); // cancelled watch
        assert s.lost(3) && !s.wanted(); // reader before GPUI wakes
        s.started = false;
        s.watching(4);
        assert !s.wanted();
        s.connected(5);
        assert !s.canStart(); // still in background
        s.visible = true;
        assert !s.lost(1) && !s.lost(3) && s.canStart();
        s.watching(6);
        assert s.lost(5) && !s.canStart(); // actual QUIC close
        s.connected(7);
        s.enabled = false;
        assert !s.wanted() && !s.canStart();
    }
}
