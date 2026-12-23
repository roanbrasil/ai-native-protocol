import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.TimeUnit;

/** SQLite helper with trusted absolute paths. One consumer per source. */
public record AnpCheckpoints(String helper, String database, String validator, String principal) {
    private int count(String mode, byte[] snapshot) throws IOException, InterruptedException {
        if (snapshot.length == 0 || snapshot.length > 65536)
            throw new IllegalArgumentException("invalid snapshot size");
        var p = new ProcessBuilder("python3","-B",helper,mode,"--",database,validator,principal)
            .redirectError(ProcessBuilder.Redirect.DISCARD).start();
        try {
            try (var out = p.getOutputStream()) { out.write(snapshot); }
            if (!p.waitFor(20, TimeUnit.SECONDS) || p.exitValue()!=0)
                throw new IOException("checkpoint operation failed");
            try (var in = p.getInputStream()) {
                int n = Integer.parseInt(new String(in.readAllBytes(),StandardCharsets.US_ASCII).trim());
                if (n<0 || n>256) throw new IOException("invalid count");
                return n;
            }
        } finally {
            if (p.isAlive()) p.destroyForcibly();
        }
    }
    public int pending(byte[] snapshot) throws IOException, InterruptedException {
        return count("pending",snapshot);
    }
    public int acknowledge(byte[] snapshot) throws IOException, InterruptedException {
        return count("ack",snapshot);
    }
}
