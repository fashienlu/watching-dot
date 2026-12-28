package dev.watchingdot.wd_android;
/** Generic build: no default destination or implicit certificate trust. */
final class WdMesh {
    static final String DEFAULT_ENDPOINT = "";
    private WdMesh() {}
    static String endpoint(String requested) { return PublicEnrollmentPolicy.origin(requested).toString(); }
    static String initialPin(String endpoint, String explicitlyVerifiedPin) {
        PublicEnrollmentPolicy.origin(endpoint);
        return PublicEnrollmentPolicy.fingerprint(explicitlyVerifiedPin);
    }
}
