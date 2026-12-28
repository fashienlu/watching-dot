package dev.watchingdot.wd_android

/** Same criteria as the Web notice composer: only images sent by Big to this paired device. */
internal fun noticeImageChoices(messages:List<Message>):List<Message> =
    messages.asSequence().filter{!it.outgoing&&it.file&&it.fileId.matches(Regex("[a-f0-9]{64}"))&&Regex("\\.(png|jpe?g|webp)$",RegexOption.IGNORE_CASE).containsMatchIn(it.body)}
        .distinctBy{it.fileId}.take(100).toList()
