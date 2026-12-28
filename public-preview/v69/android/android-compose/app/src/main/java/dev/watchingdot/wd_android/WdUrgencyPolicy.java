package dev.watchingdot.wd_android;
/** Expedited work is a best-effort OS job for a queued notification, never a new foreground session. */
public final class WdUrgencyPolicy {
    private WdUrgencyPolicy(){}
    public static boolean mayExpedite(int sdk,boolean foregroundRunning,boolean queueNonempty,boolean grant,long retryAt,long now,boolean existing){
        return sdk>=31&&!foregroundRunning&&queueNonempty&&grant&&retryAt<=now&&!existing;
    }
}
