package com.hafij.harborfiles

import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.CancellationException

class TransferCancellationTest {
    @get:Rule
    val temp = TemporaryFolder()

    @Test
    fun canceledMoveKeepsTheOriginalAndRemovesThePartialLocalFile() {
        val source = temp.newFile("document.pdf").apply { writeBytes(ByteArray(768 * 1024)) }
        val destination = temp.newFolder("destination")
        val local = LocalFs()
        var sourceDeleted = false
        val remote = object : Fs by local {
            override val isLocal = false

            override fun delete(e: Entry) {
                sourceDeleted = true
            }
        }
        val entry = Entry(source.name, source.path, false, source.length())
        var checks = 0
        assertThrows(CancellationException::class.java) {
            Transfer.move(remote, entry, local, destination.path, {
                if (++checks == 4) throw CancellationException("User closed the transfer")
            }) {}
        }
        assertTrue(source.isFile)
        assertFalse(sourceDeleted)
        assertFalse(File(destination, source.name).exists())
        assertTrue(destination.list().orEmpty().isEmpty())
    }
}
