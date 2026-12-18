package wd.monitor;
import static wd.monitor.ThermalPolicy.*;
public class ThermalPolicyTest {
    private static void check(boolean b){if(!b)throw new AssertionError();}
    public static void main(String[] x) {
        ThermalPolicy p=new ThermalPolicy();
        check(p.accept(0,370,0).state()==State.WAITING_SAFE);
        check(p.accept(5000,350,0).event()==Event.START_CAPTURE);
        check(p.accept(10000,351,2).cause()==Cause.ANDROID_THERMAL);
        for(long t=15000;t<=130000;t+=5000)check(p.accept(t,353,0).event()==Event.NONE);
        check(p.accept(135000,353,0).event()==Event.START_CAPTURE);
        check(p.accept(140000,390,0).cause()==Cause.BATTERY_LIMIT);
        for(long t=145000;t<1040000;t+=5000)check(p.accept(t,350,0).event()==Event.NONE);
        check(p.accept(1040000,350,0).event()==Event.START_CAPTURE);
        check(p.accept(1045000,null,0).event()==Event.NONE);
        check(p.accept(1050000,350,null).cause()==Cause.TELEMETRY_LOST);
        ThermalPolicy r=new ThermalPolicy();
        check(r.accept(0,350,0).state()==State.RECORDING);
        check(r.accept(5000,353,0).event()==Event.NONE);
        check(r.accept(10000,356,0).event()==Event.NONE);
        check(r.accept(20000,362,0).cause()==Cause.RAPID_RISE);
        ThermalPolicy s=new ThermalPolicy(); s.accept(0,350,0);s.accept(5000,390,0);
        s.accept(10000,350,0);check(s.accept(140000,350,0).state()==State.COOLING);
        check(s.accept(141000,350,0).event()==Event.NONE);
        System.out.println("Startup, Android heat, battery limit, rapid rise, telemetry loss, cooldown, retry hold and sample-gap protection passed.");
    }
}
