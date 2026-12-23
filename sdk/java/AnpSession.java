import com.fasterxml.jackson.databind.*;
import com.fasterxml.jackson.databind.node.ObjectNode;
import java.io.*;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.zip.DataFormatException;
import javax.net.ssl.*;

/** One verified TLS connection per profile. Close on protocol or I/O errors. */
public final class AnpSession implements AutoCloseable {
    private static final ObjectMapper JSON = new ObjectMapper()
        .enable(DeserializationFeature.FAIL_ON_READING_DUP_TREE_KEY)
        .enable(DeserializationFeature.FAIL_ON_TRAILING_TOKENS);
    private static final String[][] PROFILES = {
        {}, {"ayllu/aap/0.1","debate.decision","aap.tally"},
        {"ai-native/live/0.1","run.snapshot","run.sequence"},
        {"ai-native/offer/0.1","service.offer","offer.fixed-price"}
    };
    private final SSLSocket socket;
    private final DataInputStream input;
    private final DataOutputStream output;
    private final int code, limit;
    private final boolean compressed;

    public static AnpSession connect(SSLContext tls, String host, int port, int code,
                                     boolean compression) throws IOException {
        if (code < 1 || code > 3) throw new IllegalArgumentException("invalid profile");
        SSLSocket socket = (SSLSocket) tls.getSocketFactory().createSocket();
        try {
            SSLParameters params = socket.getSSLParameters();
            params.setEndpointIdentificationAlgorithm("HTTPS");
            socket.setSSLParameters(params);
            socket.connect(new InetSocketAddress(host, port), 5000);
            socket.setSoTimeout(5000);
            socket.startHandshake();
            return new AnpSession(socket, code, compression);
        } catch (IOException | RuntimeException ex) {
            socket.close();
            throw ex;
        }
    }

    private AnpSession(SSLSocket socket, int code, boolean compression) throws IOException {
        this.socket = socket;
        this.code = code;
        input = new DataInputStream(socket.getInputStream());
        output = new DataOutputStream(socket.getOutputStream());
        String[] p = PROFILES[code];
        int max = code == 2 ? 32768 : 16384;
        ObjectNode local = JSON.createObjectNode().put("version",1).put("code",code)
            .put("parent","ai-native/0.1").put("profile",p[0]).put("operation",p[1])
            .put("max_bytes",max).put("zlib",compression);
        local.putArray("requires").add("thread").add("report-only").add(p[2]);
        byte[] data = JSON.writeValueAsBytes(local);
        output.writeInt(data.length);
        output.write(data);
        output.flush();
        int n = input.readInt();
        if (n < 1 || n > 65536) throw new IOException("hello length");
        byte[] bytes = new byte[n];
        input.readFully(bytes);
        JsonNode peer = JSON.readTree(StandardCharsets.UTF_8.newDecoder()
            .decode(ByteBuffer.wrap(bytes)).toString());
        if (peer == null || !peer.path("max_bytes").isInt() || !peer.path("zlib").isBoolean())
            throw new IOException("invalid hello");
        int size = peer.get("max_bytes").intValue();
        boolean zlib = peer.get("zlib").booleanValue();
        if (size < 1 || size > 65520 || !peer.equals(local.put("max_bytes",size).put("zlib",zlib)))
            throw new IOException("incompatible hello");
        limit = Math.min(max,size);
        compressed = compression && zlib;
        socket.setSoTimeout(10000);
    }

    public static int discover(SSLContext tls, String host, int port, int code) throws IOException {
        try (AnpSession session = connect(tls,host,port,code,false)) { return session.limit; }
    }
    public int limit() { return limit; }
    public void send(long channel, byte[] data) throws IOException {
        if (data.length > limit) throw new IOException("peer limit");
        output.write(AiNative.encode(code,channel,data,compressed));
        output.flush();
    }
    public byte[] receive(long channel) throws IOException, DataFormatException {
        byte[] header = new byte[16];
        input.readFully(header);
        ByteBuffer b = ByteBuffer.wrap(header);
        int n = b.getInt(8), raw = b.getInt(12);
        if (n < 1 || n > raw || raw > limit) throw new IOException("frame size");
        byte[] frame = java.util.Arrays.copyOf(header,16+n);
        input.readFully(frame,16,n);
        return AiNative.decode(code,channel,frame,compressed);
    }
    public void close() throws IOException { socket.close(); }
}
