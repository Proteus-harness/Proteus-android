package dev.proteus.gpuilab;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.ImageDecoder;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.AtomicFile;
import com.google.zxing.BinaryBitmap;
import com.google.zxing.GrayscaleLuminanceSource;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.io.*;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

/** Android OS adapters only. No UI, chat state, discovery or network code. */
final class Platform {
    static final int PICK_FILE=51, PICK_QR=52, SCAN=53, PICK_IMAGES=54;
    private static final String ALIAS = "proteus-lab-identity-v1";
    private static final int LIMIT = 5 * 1024 * 1024;
    private static native void picked(int kind, long token, String name, byte[] payload);
    private static native int fileChunk(long token, byte[] payload, int length, int sizeHint);
    private static native void filePicked(long token, String name);

    private static native boolean imagePicked(long token, String name, byte[] data, byte[] preview, boolean last);

    // Called on a worker. Keys in the Android Keystore never leave the device.
    static synchronized byte[] identity(Context context, byte[] input) throws Exception {
        AtomicFile file = new AtomicFile(new File(context.getNoBackupFilesDir(), "desktop.bin"));
        KeyStore store=KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        if (input != null && input.length==0) {
            try {store.deleteEntry(ALIAS);} finally {file.delete();}
            return new byte[0];
        }
        SecretKey key=(SecretKey)store.getKey(ALIAS,null);
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        if (input==null) {
            if (!file.getBaseFile().exists() && key==null) return new byte[0];
            if (key==null || file.getBaseFile().length()>4608) throw new IOException();
            byte[] data=file.readFully();
            if (data.length<28) throw new IOException();
            cipher.init(Cipher.DECRYPT_MODE,key,new GCMParameterSpec(128,data,0,12));
            return cipher.doFinal(data,12,data.length-12);
        }
        try {
            if (key==null) {
                KeyGenerator generator=KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES,"AndroidKeyStore");
                generator.init(new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                    .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
                key=generator.generateKey();
            }
            cipher.init(Cipher.ENCRYPT_MODE,key);
            if(cipher.getIV().length!=12) throw new IOException();
            byte[] sealed=cipher.doFinal(input);
            FileOutputStream out=file.startWrite();
            try {out.write(cipher.getIV());out.write(sealed);file.finishWrite(out);}
            catch(IOException e){file.failWrite(out);throw e;}
            return new byte[0];
        }finally{Arrays.fill(input,(byte)0);}
    }
    // Only the explicit Markdown click handler calls this. Never parse an
    // intent URI or give another app file access, extras or a referrer.
    static void openWebLink(Activity activity, String url) {
        android.net.Uri uri = android.net.Uri.parse(url);
        if (!("https".equals(uri.getScheme()) || "http".equals(uri.getScheme()))
                || !uri.isHierarchical() || uri.getUserInfo() != null
                || android.text.TextUtils.isEmpty(uri.getHost())) return;
        activity.runOnUiThread(() -> {
            if (activity.isFinishing() || activity.isDestroyed()) return;
            try {
                activity.startActivity(new Intent(Intent.ACTION_VIEW, uri)
                        .addCategory(Intent.CATEGORY_BROWSABLE));
            } catch (android.content.ActivityNotFoundException | SecurityException ignored) {
                // A managed device may not have an allowed browser.
            }
        });
    }

    // Called only on the Android UI thread, after reserving a request code.
    static boolean launchPicker(Activity a, int kind, int requestCode) {
        try {
            Intent i=kind==SCAN ? new Intent(MediaStore.ACTION_IMAGE_CAPTURE) :
                new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(kind==PICK_FILE?"*/*":"image/*");
            if (kind==PICK_IMAGES) {
                i.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                i.putExtra(Intent.EXTRA_MIME_TYPES, new String[]{"image/png", "image/jpeg", "image/gif", "image/webp"});
            }
            a.startActivityForResult(i, requestCode);
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    static void pickerRejected(int kind, long token) {
        picked(kind, token, "error", null);
    }

    static void pickerCancelled(int kind, long token) {
        picked(kind, token, "", null);
    }

    static void result(Context ctx,int kind,long token,Intent data) {
        if (data == null) {
            // Nothing to read off the UI thread on Android cancellation.
            pickerCancelled(kind, token);
            return;
        }
        new Thread(() -> {
            try {
                if (kind==PICK_IMAGES) {
                    readImages(ctx, token, data);
                    return;
                }
                if (kind!=PICK_FILE) {
                    Bitmap img;
                    if (kind==SCAN) img=(Bitmap)data.getExtras().get("data");
                    else img=ImageDecoder.decodeBitmap(ImageDecoder.createSource(ctx.getContentResolver(),data.getData()),(decoder,info,src)->{
                        decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                        int edge=Math.max(info.getSize().getWidth(),info.getSize().getHeight());
                        decoder.setTargetSampleSize(Math.max(1,(edge+1535)/1536));
                    });
                    if (img == null) throw new IOException();
                    GrayscaleLuminanceSource source;
                    try {
                        int w = img.getWidth(), h = img.getHeight();
                        source = new GrayscaleLuminanceSource(w, h, QrRaster.luminance(w, h, img::getPixels));
                    } finally {
                        img.recycle();
                    }
                    String code = new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(source))).getText();
                    picked(kind,token,"",code.getBytes(java.nio.charset.StandardCharsets.UTF_8));return;
                }
                android.net.Uri uri=data.getData();
                if (uri==null || !"content".equals(uri.getScheme())) throw new IOException();
                String name=displayName(ctx, uri);
                DocumentRead result;
                try(InputStream in=ctx.getContentResolver().openInputStream(uri)) {
                    result = readDocument(in, LIMIT, (bytes, length, hint) -> fileChunk(token, bytes, length, hint));
                }
                if (result == DocumentRead.TOO_LARGE) picked(kind,token,"large",null);
                else if (result == DocumentRead.COMPLETE) filePicked(token,name);
            }catch(Exception e){picked(kind,token,"error",null);}
        },"ProteusDocument").start();
    }

    private static String displayName(Context ctx, android.net.Uri uri) {
        String name="attachment";
        try(android.database.Cursor c=ctx.getContentResolver().query(uri,
                new String[]{OpenableColumns.DISPLAY_NAME},null,null,null)){
            if (c != null && c.moveToFirst()) {
                int column = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (column >= 0 && !c.isNull(column)) {
                    String displayName = c.getString(column);
                    if (displayName != null && !displayName.isEmpty()) name = displayName;
                }
            }
        } catch (UnsupportedOperationException | IllegalStateException e) {
            // A lazy metadata cursor can fail after query() succeeds.
            // The name is optional; the stream still has to open
            // through the same resolver and URI.
        }
        return name;
    }

    // One bounded read per URI. Decode a small static preview from those exact
    // bytes on this worker; the model receives the original, not the thumbnail.
    private static void readImages(Context ctx, long token, Intent data) throws IOException {
        android.content.ClipData clip = data.getClipData();
        int count = clip == null ? 1 : clip.getItemCount();
        if (count < 1 || count > 4) {
            picked(PICK_IMAGES, token, "large", null);
            return;
        }
        int remaining = LIMIT;
        for (int i = 0; i < count; i++) {
            android.net.Uri uri = clip == null ? data.getData() : clip.getItemAt(i).getUri();
            if (uri == null || !"content".equals(uri.getScheme())) throw new IOException();
            ByteArrayOutputStream buffer = new ByteArrayOutputStream();
            try (InputStream in = ctx.getContentResolver().openInputStream(uri)) {
                DocumentRead status = readDocument(in, remaining, (block, length, hint) -> {
                    buffer.write(block, 0, length);
                    return 1;
                });
                if (status != DocumentRead.COMPLETE) {
                    picked(PICK_IMAGES, token, "large", null);
                    return;
                }
            }
            byte[] original = buffer.toByteArray();
            remaining -= original.length;
            Bitmap bitmap = ImageDecoder.decodeBitmap(
                    ImageDecoder.createSource(java.nio.ByteBuffer.wrap(original)), (decoder, info, source) -> {
                        decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                        int edge = Math.max(info.getSize().getWidth(), info.getSize().getHeight());
                        decoder.setTargetSampleSize(1 + (edge - 1) / 128);
                    });
            ByteArrayOutputStream preview = new ByteArrayOutputStream();
            try {
                if (!bitmap.compress(Bitmap.CompressFormat.PNG, 100, preview)) throw new IOException();
            } finally { bitmap.recycle(); }
            if (!imagePicked(token, displayName(ctx, uri), original, preview.toByteArray(), i + 1 == count)) return;
        }
    }

    private enum DocumentRead { COMPLETE, TOO_LARGE, RETIRED }
    private interface DocumentSink {
        // Positive: accepted; zero: picker retired; negative: transfer failed.
        int append(byte[] bytes, int length, int sizeHint);
    }

    /** Borrow one Java block; native code owns the bytes that reach the composer. */
    private static DocumentRead readDocument(InputStream in, int limit, DocumentSink sink) throws IOException {
        final int block = 32 * 1024;
        int hint = 0;
        if (in instanceof FileInputStream) {
            try {
                int available = in.available();
                if (available > 0 && available <= limit) hint = available;
            } catch (IOException | UnsupportedOperationException ignored) {
                // Not all descriptors support a size hint.
            }
        }
        byte[] bytes = new byte[block];
        int size = 0;
        while (size < limit) {
            int n = in.read(bytes, 0, Math.min(bytes.length, limit - size));
            if (n < 0) return DocumentRead.COMPLETE;
            if (n == 0) {
                // Some content providers stall a bulk read instead of
                // returning EOF. Keep the existing single-byte fallback.
                int next = in.read();
                if (next < 0) return DocumentRead.COMPLETE;
                bytes[0] = (byte) next;
                n = 1;
            }
            int status = sink.append(bytes, n, hint);
            if (status == 0) return DocumentRead.RETIRED;
            if (status < 0) throw new IOException("Attachment transfer failed");
            size += n;
            hint = 0;
        }
        return in.read() < 0 ? DocumentRead.COMPLETE : DocumentRead.TOO_LARGE;
    }
}
