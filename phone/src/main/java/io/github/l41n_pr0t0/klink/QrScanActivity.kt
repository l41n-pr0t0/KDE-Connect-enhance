package io.github.l41n_pr0t0.klink

import android.Manifest
import android.content.pm.PackageManager
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.NotFoundException
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** Scans a Knit pairing QR code (`knit://pair?...`) locally using CameraX and ZXing. */
class QrScanActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            QrScanScreen(
                onScanned = { uri ->
                    Link.send("pair-qr-scan $uri")
                    Toast.makeText(this, getString(R.string.qr_connecting), Toast.LENGTH_SHORT).show()
                    finish()
                },
                onClose = { finish() },
            )
        }
    }
}

@Composable
private fun QrScanScreen(onScanned: (String) -> Unit, onClose: () -> Unit) {
    val context = LocalContext.current
    var granted by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    var status by remember { mutableStateOf<String?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        granted = ok
    }
    LaunchedEffect(Unit) {
        if (!granted) ask.launch(Manifest.permission.CAMERA)
    }

    Box(Modifier.fillMaxSize().background(Color(0xFF16161A))) {
        if (granted) {
            CameraQrPreview(
                onText = { raw ->
                    if (raw.startsWith("knit://pair?")) {
                        onScanned(raw)
                        true
                    } else {
                        status = context.getString(R.string.qr_invalid)
                        false
                    }
                },
            )
            Text(
                text = status ?: stringResource(R.string.scan_qr_hint),
                color = Color(0xFFF3F3F6),
                fontSize = 14.sp,
                textAlign = TextAlign.Center,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(horizontal = 24.dp, vertical = 48.dp)
                    .background(Color(0xCC16161A))
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            )
        } else {
            Column(
                Modifier.align(Alignment.Center).padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Text(
                    text = stringResource(R.string.qr_camera_needed),
                    color = Color(0xFFF3F3F6),
                    textAlign = TextAlign.Center,
                )
                Button(onClick = { ask.launch(Manifest.permission.CAMERA) }) {
                    Text(stringResource(R.string.scan_qr))
                }
                Button(onClick = onClose) {
                    Text(stringResource(R.string.cancel))
                }
            }
        }
    }
}

@Composable
private fun CameraQrPreview(onText: (String) -> Boolean) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current
    val executor = remember { Executors.newSingleThreadExecutor() }
    val done = remember { AtomicBoolean(false) }
    val mainExecutor = remember { ContextCompat.getMainExecutor(context) }

    DisposableEffect(Unit) {
        onDispose { executor.shutdown() }
    }

    AndroidView(
        modifier = Modifier.fillMaxSize(),
        factory = { ctx ->
            val previewView = PreviewView(ctx)
            val future = ProcessCameraProvider.getInstance(ctx)
            future.addListener({
                val provider = future.get()
                val preview = Preview.Builder().build().also {
                    it.surfaceProvider = previewView.surfaceProvider
                }
                val reader = MultiFormatReader().apply {
                    setHints(mapOf(DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE)))
                }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                analysis.setAnalyzer(executor) { image ->
                    decodeQr(image, reader, done) { text ->
                        mainExecutor.execute {
                            if (onText(text)) {
                                done.set(true)
                            }
                        }
                    }
                }
                provider.unbindAll()
                provider.bindToLifecycle(lifecycle, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis)
            }, mainExecutor)
            previewView
        },
    )
}

private fun decodeQr(
    image: ImageProxy,
    reader: MultiFormatReader,
    done: AtomicBoolean,
    onFound: (String) -> Unit,
) {
    try {
        if (done.get()) return
        val y = image.planes.firstOrNull() ?: return
        val buf = y.buffer
        val data = ByteArray(buf.remaining())
        buf.get(data)
        val source = PlanarYUVLuminanceSource(
            data,
            y.rowStride,
            image.height,
            0,
            0,
            image.width,
            image.height,
            false,
        )
        val result = reader.decodeWithState(BinaryBitmap(HybridBinarizer(source)))
        onFound(result.text)
    } catch (_: NotFoundException) {
        // Frame had no QR code; wait for next frame.
    } catch (_: Throwable) {
        // Keep scanning on transient camera/decoder errors.
    } finally {
        reader.reset()
        image.close()
    }
}
