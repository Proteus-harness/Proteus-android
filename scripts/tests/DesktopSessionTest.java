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
        assert s.update(2, 41, 1, 0, 0, -1, -1, 100);
        assert s.title().equals("Думаю") && s.age(1300) == 1200;
        assert !s.update(1, 0, 0, 0, 0, -1, -1, 0);
        assert s.update(2, 41, 2, 3, 1, 54, 42, 500);
        assert s.detail().equals("Активных инструментов: 3 · В очереди: 1 · Контекст: 54% · Выход: 42 ток.");
        assert s.age(4100) == 4000 && s.canCancel(); // updates don't reset the clock
        assert !s.requestCancel(40) && s.requestCancel(41) && !s.requestCancel(41);
        assert s.update(2, 41, 3, 0, 0, 55, 43, 6000) && !s.canCancel();
        assert s.cancelFailed(41) && s.title().equals("Остановка не подтверждена");
        assert s.update(2, 42, 4, 0, 0, -1, -1, 6300);
        assert !s.cancelFailed(41) && !s.requestCancel(41);
        assert s.age(6400) == 100 && s.title().equals("Нужно подтверждение");
        s.watching(3);
        assert !s.requestCancel(42) && s.ticket() == 0 && s.age(9000) == 0;
        assert !s.update(2, 42, 3, 0, 0, 0, 99, 0);
        assert s.update(3, 0, 6, 0, 0, -1, -1, 0);
        assert !s.canCancel() && s.title().equals("Нужен ответ на компьютере");
        assert !s.lost(2) && s.wanted(); // cancelled watch
        assert s.lost(3) && !s.wanted() && !s.update(3, 44, 1, 0, 0, -1, -1, 0); // reader before GPUI wakes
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
