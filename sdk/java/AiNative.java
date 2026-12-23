import java.nio.ByteBuffer;
import java.util.Arrays;
import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

/** Binary v1 framing for application-validated octets. */
public final class AiNative {
    private AiNative() {}
    private static void check(int code, long channel, int raw) {
        if (code < 1 || code > 3 || channel < 1 || channel > 0xffffffffL ||
            raw < 1 || raw > (code == 2 ? 32768 : 16384))
            throw new IllegalArgumentException("invalid route or size");
    }
    public static byte[] encode(int code, long channel, byte[] data, boolean compression) {
        check(code, channel, data.length);
        byte[] body = data;
        if (compression && data.length >= 256) {
            Deflater encoder = new Deflater(1);
            try {
                encoder.setInput(data);
                encoder.finish();
                byte[] tmp = new byte[data.length];
                int n = encoder.deflate(tmp);
                if (encoder.finished() && n < data.length) {
                    code |= 128;
                    body = Arrays.copyOf(tmp, n);
                }
            } finally { encoder.end(); }
        }
        return ByteBuffer.allocate(16 + body.length).putInt(0x414e0100 | code)
            .putInt((int)channel).putInt(body.length).putInt(data.length).put(body).array();
    }
    public static byte[] decode(int code, long channel, byte[] frame, boolean compression)
            throws DataFormatException {
        if (frame.length <= 16 || frame.length > 65536) throw new DataFormatException();
        ByteBuffer b = ByteBuffer.wrap(frame);
        int tag = b.getInt(), route = b.getInt(), n = b.getInt(), raw = b.getInt();
        check(code, channel, raw);
        if ((tag & ~128) != (0x414e0100 | code) || route != (int)channel || n != b.remaining())
            throw new DataFormatException();
        if ((tag & 128) == 0) {
            if (n != raw) throw new DataFormatException();
            return Arrays.copyOfRange(frame, 16, frame.length);
        }
        if (!compression || n >= raw) throw new DataFormatException();
        Inflater decoder = new Inflater();
        try {
            decoder.setInput(frame, 16, n);
            byte[] out = new byte[raw + 1];
            if (decoder.inflate(out) != raw || !decoder.finished() || decoder.getRemaining() != 0)
                throw new DataFormatException();
            return Arrays.copyOf(out, raw);
        } finally { decoder.end(); }
    }
}
