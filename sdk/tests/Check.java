public class Check {
    public static void main(String[] args) throws Exception {
        byte[] data = System.in.readNBytes(65537);
        int code = Integer.parseInt(args[1]);
        boolean zlib = args[2].equals("zlib");
        System.out.write(args[0].equals("pack") ? AiNative.encode(code, 42, data, zlib)
                                               : AiNative.decode(code, 42, data, zlib));
        System.out.flush();
    }
}
