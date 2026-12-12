package dev.proteus.remote

import android.util.Size
import androidx.activity.compose.BackHandler
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

@Composable
fun Scanner(done: (String?) -> Unit) {
    val context = LocalContext.current
    val owner = LocalLifecycleOwner.current
    val onComplete by rememberUpdatedState(done)
    val view = remember(context) {
        PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE }
    }
    BackHandler { onComplete(null) }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { onComplete(null) }) { Icon(Icons.Rounded.Close, "Закрыть сканер") }
            Text("Наведите камеру на QR-код", style = MaterialTheme.typography.titleMedium)
        }
        Box(Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
            AndroidView({ view }, Modifier.fillMaxSize())
            Box(
                Modifier.fillMaxWidth(0.8f).aspectRatio(1f)
                    .border(2.dp, Color.White.copy(alpha = 0.85f), RoundedCornerShape(26.dp)),
            )
        }
    }
    DisposableEffect(owner, view) {
        val active = AtomicBoolean(true)
        val provider = ProcessCameraProvider.getInstance(context)
        val executor = Executors.newSingleThreadExecutor()
        val preview = Preview.Builder().build().also { it.setSurfaceProvider(view.surfaceProvider) }
        val analysis = ImageAnalysis.Builder()
            .setResolutionSelector(
                ResolutionSelector.Builder().setResolutionStrategy(
                    ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER),
                ).build(),
            )
            .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
            .build()
        val reader = QrReader()
        analysis.setAnalyzer(executor) { image ->
            try {
                val plane = image.planes.first()
                val value = reader.decode(plane.buffer, image.width, image.height, plane.rowStride)
                if (value != null) context.mainExecutor.execute {
                    if (active.compareAndSet(true, false)) onComplete(value)
                }
            } finally {
                image.close()
            }
        }
        var camera: ProcessCameraProvider? = null
        provider.addListener({
            if (active.get()) {
                try {
                    camera = provider.get().also {
                        val lens = if (it.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA)) CameraSelector.DEFAULT_BACK_CAMERA
                        else CameraSelector.DEFAULT_FRONT_CAMERA
                        it.bindToLifecycle(owner, lens, preview, analysis)
                    }
                } catch (_: Exception) {
                    if (active.compareAndSet(true, false)) onComplete("")
                }
            }
        }, context.mainExecutor)
        onDispose {
            active.set(false)
            analysis.clearAnalyzer()
            camera?.unbind(preview, analysis)
            executor.shutdown()
        }
    }
}
