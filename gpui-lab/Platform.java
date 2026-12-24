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
import com.google.zxing.RGBLuminanceSource;
import com.google.zxing.common.HybridBinarizer;
import com.google.zxing.qrcode.QRCodeReader;
import java.io.*;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

/** Android OS adapters only. No UI, chat state, discovery or network code. */
final class Platform {
    static final int PICK_FILE=51, PICK_QR=52, SCAN=53;
    private static final String ALIAS = "proteus-lab-identity-v1";
    private static final int LIMIT = 5 * 1024 * 1024;
    private static native void picked(int kind, long token, String name, byte[] payload);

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
            if (key==null || file.getBaseFile().length()>4096) throw new IOException();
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
    // Called only on the Android UI thread, after reserving a request code.
    static boolean launchPicker(Activity a, int kind, int requestCode) {
        try {
            Intent i=kind==SCAN ? new Intent(MediaStore.ACTION_IMAGE_CAPTURE) :
                new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                    .setType(kind==PICK_FILE?"*/*":"image/*");
            a.startActivityForResult(i, requestCode);
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    static void pickerRejected(int kind, long token) {
        picked(kind, token, "error", null);
    }

    static void result(Context ctx,int kind,long token,Intent data) {
        new Thread(() -> {
            try {
                if (data==null){picked(kind,token,"",null);return;}
                if (kind!=PICK_FILE) {
                    Bitmap img;
                    if (kind==SCAN) img=(Bitmap)data.getExtras().get("data");
                    else img=ImageDecoder.decodeBitmap(ImageDecoder.createSource(ctx.getContentResolver(),data.getData()),(decoder,info,src)->{
                        decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                        int edge=Math.max(info.getSize().getWidth(),info.getSize().getHeight());
                        decoder.setTargetSampleSize(Math.max(1,(edge+1535)/1536));
                    });
                    if (img == null) throw new IOException();
                    int w,h;
                    int[] rgb;
                    try {
                        w=img.getWidth();h=img.getHeight();
                        if ((long)w*h>4000000) throw new IOException();
                        rgb=new int[w*h];
                        img.getPixels(rgb,0,w,0,0,w,h);
                    } finally {
                        img.recycle();
                    }
                    String code=new QRCodeReader().decode(new BinaryBitmap(new HybridBinarizer(new RGBLuminanceSource(w,h,rgb)))).getText();
                    picked(kind,token,"",code.getBytes(java.nio.charset.StandardCharsets.UTF_8));return;
                }
                android.net.Uri uri=data.getData();
                if (uri==null || !"content".equals(uri.getScheme())) throw new IOException();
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
                byte[] bytes;
                try(InputStream in=ctx.getContentResolver().openInputStream(uri)) {
                    bytes = readDocument(in);
                }
                if (bytes == null) picked(kind,token,"large",null);
                else picked(kind,token,name,bytes);
            }catch(Exception e){picked(kind,token,"error",null);}
        },"ProteusDocument").start();
    }

    /** Keep backing storage within the attachment limit, even on growth. */
    private static byte[] readDocument(InputStream in) throws IOException {
        final int block = 32 * 1024;
        // For streams backed by an ordinary file, available() often
        // covers the whole attachment. Other providers may report zero or a
        // partial amount, so the read loop still enforces the actual limit.
        int hint = 0;
        try {
            hint = in.available();
        } catch (IOException | UnsupportedOperationException ignored) {
            // A provider need not support a size hint to supply the file.
        }
        // A generic provider may overestimate what it can return in this
        // stream. Commit at most two blocks up front in that case. Ordinary
        // file streams keep the one-buffer path for a known available size.
        int initialLimit = in instanceof FileInputStream ? LIMIT : 2 * block;
        int initial = hint > block && hint <= LIMIT ? Math.min(hint, initialLimit) : block;
        byte[] bytes = new byte[initial];
        int size = 0;
        for (;;) {
            int room = bytes.length - size;
            int n = room == 0 ? 0 : in.read(bytes, size, Math.min(block, room));
            if (n < 0) break;
            if (n > 0) {
                size += n;
                continue;
            }
            // Check EOF before growing. One extra byte distinguishes a full
            // attachment from an oversized one, without retaining that byte.
            int next = in.read();
            if (next < 0) break;
            if (size == LIMIT) return null;
            if (room == 0) bytes = Arrays.copyOf(bytes, Math.min(LIMIT, size * 2));
            bytes[size++] = (byte) next;
        }
        return size == bytes.length ? bytes : Arrays.copyOf(bytes, size);
    }
}
