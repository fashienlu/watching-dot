package dev.watchingdot.wd_android;
import org.junit.Test;
import static org.junit.Assert.*;
public class WdWakeGateTest {
 @Test public void signalBeforeRegistrationForcesRetry(){
  WdWakeGate<Object> g=new WdWakeGate<>();long old=g.generation();assertNull(g.signal());assertFalse(g.register(new Object(),old));
 }
 @Test public void signalAfterRegistrationDetachesExactConnection(){
  WdWakeGate<Object> g=new WdWakeGate<>();Object c=new Object();assertTrue(g.register(c,g.generation()));assertSame(c,g.signal());assertNull(g.signal());
 }
 @Test public void staleLeaveCannotRemoveNewConnection(){
  WdWakeGate<Object> g=new WdWakeGate<>();Object a=new Object(),b=new Object();assertTrue(g.register(a,g.generation()));assertSame(a,g.signal());assertTrue(g.register(b,g.generation()));g.leave(a);assertSame(b,g.signal());
 }
 @Test public void cleanStopDetachesWithoutImplicitRestart(){WdWakeGate<Object> g=new WdWakeGate<>();Object c=new Object();g.register(c,g.generation());assertSame(c,g.clear());assertNull(g.clear());}
 @Test public void expediteOnlyActualPendingWork(){
  assertTrue(WdUrgencyPolicy.mayExpedite(31,false,true,true,0,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(30,false,true,true,0,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(36,true,true,true,0,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(36,false,false,true,0,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(36,false,true,false,0,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(36,false,true,true,51,50,false));
  assertFalse(WdUrgencyPolicy.mayExpedite(36,false,true,true,0,50,true));
 }
}
