package app.linkagent

import android.Manifest.permission.CAMERA
import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.ImageFormat
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.media.ImageReader
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.view.SurfaceHolder
import android.view.SurfaceView
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.ReaderException
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader

/** Shows the camera until it sees a QR code, then returns its text. Pictures are never stored. */
class ScanActivity : Activity(), SurfaceHolder.Callback {
    private val thread = HandlerThread("scan").apply { start() }
    private val handler = Handler(thread.looper)
    private val reader = ImageReader.newInstance(WIDTH, HEIGHT, ImageFormat.YUV_420_888, 2)
    @Volatile private var camera: CameraDevice? = null
    @Volatile private var opening = false
    @Volatile private var surfaceReady = false
    private lateinit var view: SurfaceView

    override fun onCreate(saved: Bundle?) {
        super.onCreate(saved)
        setContentView(R.layout.scan)
        view = findViewById(R.id.preview)
        // The sensor is mounted sideways, so its 4:3 picture is 3:4 on an upright phone.
        view.layoutParams.height = resources.displayMetrics.widthPixels * WIDTH / HEIGHT
        view.holder.setFixedSize(WIDTH, HEIGHT)
        view.holder.addCallback(this)
        reader.setOnImageAvailableListener({ read() }, handler)
        if (checkSelfPermission(CAMERA) != PackageManager.PERMISSION_GRANTED) requestPermissions(arrayOf(CAMERA), 1)
    }

    override fun onRequestPermissionsResult(request: Int, names: Array<String>, results: IntArray) {
        if (results.firstOrNull() == PackageManager.PERMISSION_GRANTED) open() else fail()
    }

    override fun surfaceCreated(h: SurfaceHolder) {}
    override fun surfaceChanged(h: SurfaceHolder, f: Int, w: Int, he: Int) {
        surfaceReady = true
        open()
    }

    override fun surfaceDestroyed(h: SurfaceHolder) {
        surfaceReady = false
        camera?.close()
        camera = null
    }

    override fun onDestroy() {
        camera?.close()
        thread.quitSafely()
        super.onDestroy()
    }

    private fun fail() = finish("error", getString(R.string.no_camera))

    private fun finish(key: String, value: String) = runOnUiThread {
        if (!isFinishing) {
            setResult(RESULT_OK, Intent().putExtra(key, value))
            finish()
        }
    }

    @SuppressLint("MissingPermission") // checked on the first line
    private fun open() {
        if (!surfaceReady || camera != null || opening || checkSelfPermission(CAMERA) != PackageManager.PERMISSION_GRANTED) return
        val m = getSystemService(CameraManager::class.java)
        try {
            val back = m.cameraIdList.firstOrNull {
                m.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) == CameraCharacteristics.LENS_FACING_BACK
            } ?: m.cameraIdList.firstOrNull() ?: return fail()
            opening = true
            m.openCamera(back, object : CameraDevice.StateCallback() {
                override fun onOpened(c: CameraDevice) {
                    opening = false
                    if (!surfaceReady) return c.close()
                    camera = c
                    // The screen may be closing right now.
                    runCatching { start(c) }.onFailure { if (surfaceReady) fail() }
                }
                override fun onDisconnected(c: CameraDevice) {
                    opening = false
                    c.close()
                    if (camera === c) camera = null
                }
                override fun onError(c: CameraDevice, e: Int) {
                    opening = false
                    c.close()
                    fail()
                }
            }, handler)
        } catch (e: Exception) {
            opening = false
            fail()
        }
    }

    private fun start(c: CameraDevice) {
        val targets = listOf(view.holder.surface, reader.surface)
        @Suppress("DEPRECATION")
        c.createCaptureSession(targets, object : CameraCaptureSession.StateCallback() {
            override fun onConfigured(s: CameraCaptureSession) {
                val r = c.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW)
                targets.forEach(r::addTarget)
                r.set(CaptureRequest.CONTROL_AF_MODE, CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
                runCatching { s.setRepeatingRequest(r.build(), null, handler) }.onFailure { fail() }
            }
            override fun onConfigureFailed(s: CameraCaptureSession) = fail()
        }, handler)
    }

    private fun read() {
        val image = reader.acquireLatestImage() ?: return
        val (gray, stride) = image.use {
            val p = it.planes[0]
            ByteArray(p.buffer.remaining()).also(p.buffer::get) to p.rowStride
        }
        val full = if (gray.size >= stride * HEIGHT) gray else gray.copyOf(stride * HEIGHT)
        val picture = PlanarYUVLuminanceSource(full, stride, HEIGHT, 0, 0, WIDTH, HEIGHT, false)
        try {
            val text = QRCodeReader().decode(BinaryBitmap(HybridBinarizer(picture)), mapOf(DecodeHintType.TRY_HARDER to true)).text
            finish("code", text)
        } catch (_: ReaderException) {
            // No code in this picture; the next one comes in a moment.
        }
    }

    private companion object {
        const val WIDTH = 1280
        const val HEIGHT = 960
    }
}
