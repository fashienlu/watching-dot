package dev.watchingdot.wd_android

import org.junit.Assert.*
import org.junit.Test

class NoticeImageChoicesTest {
    @Test fun onlyBigDeliveredImagesCanBeSelected(){
        val a=Message(1,false,"sample.png",true,fileId="a".repeat(64))
        val b=Message(2,true,"out.jpg",true,fileId="b".repeat(64))
        val c=Message(3,false,"not-image.pdf",true,fileId="c".repeat(64))
        val d=Message(4,false,"broken.png",true,fileId="bad")
        val dup=a.copy(seq=5)
        assertEquals(listOf(a),noticeImageChoices(listOf(a,b,c,d,dup)))
    }
}
