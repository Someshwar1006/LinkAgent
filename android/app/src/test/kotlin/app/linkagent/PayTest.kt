package app.linkagent

import android.content.pm.PackageManager
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment

/** Payment apps block payments while any app can press buttons or draw over them. LinkAgent must never be such an app. */
@RunWith(RobolectricTestRunner::class)
class PayTest {
    @Test fun leavesPaymentAppsAlone() {
        val c = RuntimeEnvironment.getApplication()
        val me = c.packageManager.getPackageInfo(c.packageName, PackageManager.GET_SERVICES or PackageManager.GET_PERMISSIONS or PackageManager.GET_RECEIVERS)
        val never = setOf("android.permission.BIND_ACCESSIBILITY_SERVICE", "android.permission.SYSTEM_ALERT_WINDOW", "android.permission.BIND_DEVICE_ADMIN",
            "android.permission.BIND_VPN_SERVICE", "android.permission.BIND_INPUT_METHOD")
        assertEquals(emptyList<String>(), me.services.orEmpty().filter { it.permission in never }.map { it.name })
        assertEquals(emptyList<String>(), me.receivers.orEmpty().filter { it.permission in never }.map { it.name })
        assertEquals(emptyList<String>(), me.requestedPermissions.orEmpty().filter { it in never })
    }
}
