package dev.watchingdot.wd_android

import org.junit.Test
import org.json.JSONObject
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.junit.runner.RunWith
import org.robolectric.RuntimeEnvironment

@RunWith(RobolectricTestRunner::class)
@Config(sdk=[34])
class WdPriorityAckTest {
    @Test fun confirmedCommandNotRepublishedAfterPageYieldAndReplay(){
        val prefs=RuntimeEnvironment.getApplication().getSharedPreferences("synthetic-priority-journal",0)
        prefs.edit().clear().commit()
        val published=mutableListOf<Long>()
        val sent=mutableListOf<Long>()
        fun process(seq:Long) =
          AckJournal(prefs,{s,_->s},{s,_->s}).deliver("qa",seq,"qa.$seq",{body->
            check(body=="synthetic-$seq")
            sent.add(seq)
            JSONObject().put("id","qa.$seq").put("source","qa").put("target","big").put("kind","text").put("seq",100+seq)
          }){
            published.add(seq)
            "synthetic-$seq"
          }
        var allowed=true
        val rows=listOf(1L,2L,3L)
        // Stop after one verified ACK, before cursor commit.
        check(Delivery.consumeWhile(rows,{allowed}){seq->process(seq);allowed=false}==1)
        check(prefs.getLong("wd-confirmed-qa",0)==1L)
        allowed=true
        // Same full page from old cursor. Confirmed ACK should not be sent again.
        check(Delivery.consumeWhile(rows,{allowed},::process)==3)
        check(published==rows && sent==rows)
        check(prefs.getLong("wd-confirmed-qa",0)==3L)
    }
}
