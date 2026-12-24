package com.hafij.harborfiles

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class FerryTest {
    @Test fun addressesPeopleType() {
        assertEquals("192.168.1.5:8767", ferryAddress(" 192.168.1.5 "))
        assertEquals("10.0.0.2:9000", ferryAddress("10.0.0.2:9000"))
        for (bad in listOf("", "my-pc", "1.2.3", "300.1.1.1", "1.2.3.4:0", "1.2.3.4:99999", "1.2.3.4/x")) assertNull(bad, ferryAddress(bad))
    }

    @Test fun changelogHasThisVersionOnTop() {
        val log = parseChangelog(File("src/main/assets/CHANGELOG.md").readText())
        val version = Regex("versionName = \"(.+?)\"").find(File("build.gradle.kts").readText())!!.groupValues[1]
        assertEquals(version, log[0].version)
        assertEquals(4, log.take(4).size)
        assertTrue(log.all { it.changes.isNotEmpty() })
        assertEquals("Fixed" to "Tapping an APK installs it again.", log.first { it.version == "0.1.28" }.changes[0])
    }
}
