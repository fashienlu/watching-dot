package dev.watchingdot.wd_android;

/** Pure, platform-independent decision functions. A missing durable opt-in is false. */
public final class WdRealtimePolicy {
    private WdRealtimePolicy() {}
    public enum Decision { START, NO_ACTION, CLEAR_AND_STOP }

    public static Decision replacement(boolean requested, boolean eligible) {
        if (!requested) return Decision.NO_ACTION;
        return eligible ? Decision.START : Decision.CLEAR_AND_STOP;
    }

    public static boolean allowStart(boolean explicitRequest, boolean manualTokenMatches,
                                     boolean requested, boolean eligible) {
        return eligible && (explicitRequest ? manualTokenMatches : requested);
    }

    public static boolean intentAfterForeground(boolean explicitRequest, boolean foregroundSucceeded,
                                                boolean previousRequested) {
        // Never infer desire from a package replacement or a failed explicit start.
        return previousRequested || (explicitRequest && foregroundSucceeded);
    }

    public static boolean clearIntent(boolean userStop, boolean masterOff, boolean authorizationRevoked) {
        return userStop || masterOff || authorizationRevoked;
    }
}
