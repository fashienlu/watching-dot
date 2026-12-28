package dev.watchingdot.wd_android

import android.content.Context
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import kotlinx.coroutines.*

internal suspend fun prepareDirect(c:Context,uris:List<Uri>,tree:Boolean):DirectUpload=withContext(Dispatchers.IO){
    check(uris.size in 1..4096 && (!tree || uris.size==1))
    val resolver=c.contentResolver
    val files=mutableListOf<DirectUpload.Entry>()
    val visited=hashSetOf<String>()
    fun append(uri:Uri,parent:String,name:String,dir:Boolean){
        ensureActive()
        require(files.size<4096 && uri.scheme=="content")
        DirectUpload.component(name)
        val path=parent+name
        require(path.length<=512 && path.count{it=='/'}<24)
        val source=if(dir)null else DirectUpload.Source{checkNotNull(resolver.openInputStream(uri))}
        files.add(DirectUpload.Entry(path,source))
    }
    if(tree){
        val root=uris.single()
        require(root.scheme=="content" && DocumentsContract.isTreeUri(root))
        fun visit(id:String,parent:String,depth:Int){
            ensureActive()
            require(depth<=24 && visited.add(id))
            val uri=DocumentsContract.buildDocumentUriUsingTree(root,id)
            val (name,dir)=checkNotNull(resolver.query(uri,arrayOf(Document.COLUMN_DISPLAY_NAME,
                Document.COLUMN_MIME_TYPE),null,null,null)).use{
                check(it.moveToFirst())
                it.getString(0) to (it.getString(1)==Document.MIME_TYPE_DIR)
            }
            append(uri,parent,name,dir)
            if(dir){
                val children=DocumentsContract.buildChildDocumentsUriUsingTree(root,id)
                val ids=checkNotNull(resolver.query(children,arrayOf(Document.COLUMN_DOCUMENT_ID),null,null,null)).use{
                    val result=mutableListOf<String>()
                    while(it.moveToNext()){require(result.size<4096-files.size);result.add(it.getString(0))}
                    check(!it.extras.getBoolean(DocumentsContract.EXTRA_LOADING))
                    result
                }
                ids.sorted().forEach{visit(it,parent+name+"/",depth+1)}
            }
        }
        visit(DocumentsContract.getTreeDocumentId(root),"",1)
    }else for(uri in uris){
        require(uri.scheme=="content")
        val name=checkNotNull(resolver.query(uri,arrayOf(Document.COLUMN_DISPLAY_NAME),null,null,null))
            .use{check(it.moveToFirst());it.getString(0)}
        append(uri,"",name,false)
    }
    runInterruptible{DirectUpload(files)}
}
