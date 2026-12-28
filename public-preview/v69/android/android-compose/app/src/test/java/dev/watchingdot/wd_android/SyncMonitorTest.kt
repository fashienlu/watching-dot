package dev.watchingdot.wd_android
import org.junit.Test
class SyncMonitorTest {
    @Test fun nestingAndFailure(){
        val guard=SyncMonitor()
        guard.enter(LockStage.CAPTURE){
            val first=guard.owner!!
            runCatching {guard.enter(LockStage.HISTORY){
                guard.stage(LockStage.NETWORK){
                    check(guard.owner==first.copy(category=LockStage.NETWORK))
                    error("synthetic")
                }
            }}
            check(guard.owner==first)
            guard.stage(LockStage.COMMIT){check(guard.owner?.category==LockStage.COMMIT)}
        }
        check(guard.owner==null)
    }
}
