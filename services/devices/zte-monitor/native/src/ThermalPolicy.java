package wd.monitor;

import java.util.ArrayDeque;
import java.util.Deque;

/** Device-side camera guard. All timestamps are monotonic elapsed milliseconds. */
public final class ThermalPolicy {
    public enum State { WAITING_SAFE, RECORDING, COOLING }
    public enum Event { NONE, START_CAPTURE, STOP_CAPTURE }
    public enum Cause { NONE, BATTERY_LIMIT, ANDROID_THERMAL, RAPID_RISE, TELEMETRY_LOST }
    public record Result(State state, Event event, Cause cause) {}
    private record Sample(long at, int batteryTenths) {}
    private final Deque<Sample> samples = new ArrayDeque<>();
    private State state = State.WAITING_SAFE;
    private Cause cause = Cause.NONE;
    private long last = -1, lastHold = -1, coolingSince = -1, holdUntil = -1;
    private int misses;

    public Result accept(long now, Integer batteryTenths, Integer androidThermal) {
        if (now < 0 || now <= last) return new Result(state, Event.NONE, cause);
        if (last >= 0 && now - last > 12000) { coolingSince = -1; samples.clear(); }
        last = now;
        boolean valid = batteryTenths != null && batteryTenths >= -300 && batteryTenths <= 800
                && androidThermal != null && androidThermal >= 0 && androidThermal <= 6;
        misses = valid ? 0 : Math.min(2, misses + 1);
        if (state == State.RECORDING) {
            while (!samples.isEmpty() && now - samples.peekFirst().at() > 31000) samples.removeFirst();
            Cause trip = Cause.NONE;
            if (misses >= 2) trip = Cause.TELEMETRY_LOST;
            else if (valid && batteryTenths >= 390) trip = Cause.BATTERY_LIMIT;
            else if (valid && androidThermal >= 2) trip = Cause.ANDROID_THERMAL;
            else if (valid && !samples.isEmpty() && now - samples.peekFirst().at() >= 18000
                    && batteryTenths - samples.peekFirst().batteryTenths() >= 12) trip = Cause.RAPID_RISE;
            if (trip != Cause.NONE) {
                holdUntil=now+((lastHold>=0&&now-lastHold<=3600000L)?900000L:120000L);
                lastHold=now; cause=trip; state=State.COOLING; coolingSince=-1; samples.clear();
                return new Result(state, Event.STOP_CAPTURE, cause);
            }
            if (valid) samples.addLast(new Sample(now,batteryTenths));
        } else if (!valid || batteryTenths > 360 || androidThermal >= 2) {
            coolingSince = -1;
        } else if (state == State.WAITING_SAFE || now >= holdUntil &&
                coolingSince >= 0 && now - coolingSince >= 120000L) {
            state=State.RECORDING; cause=Cause.NONE; samples.addLast(new Sample(now,batteryTenths));
            return new Result(state, Event.START_CAPTURE, cause);
        } else if (coolingSince < 0) {
            coolingSince = now;
        }
        return new Result(state, Event.NONE, cause);
    }
}
