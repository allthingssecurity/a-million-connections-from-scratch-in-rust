// The referee for chapter 13: Java's NIO, the shortest echo server we
// could write on it. One thread and one Selector, which on Linux is an
// epoll set and on the Mac a kqueue: chapter 4's loop, written in Java.
//
//   java -cp OUT EchoNio [PORT [PORTS]]   (127.0.0.1, port 10000, 1 port)
//
// Once a second it prints what it holds.
import java.io.IOException;
import java.lang.management.ManagementFactory;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import java.nio.channels.SelectionKey;
import java.nio.channels.Selector;
import java.nio.channels.ServerSocketChannel;
import java.nio.channels.SocketChannel;

public class EchoNio {
    public static void main(String[] args) throws IOException {
        int port = args.length > 0 ? Integer.parseInt(args[0]) : 10000;
        int ports = args.length > 1 ? Integer.parseInt(args[1]) : 1;
        Selector selector = Selector.open();
        for (int k = 0; k < ports; k++) {
            ServerSocketChannel server = ServerSocketChannel.open();
            server.bind(new InetSocketAddress("127.0.0.1", port + k), 1024);
            server.configureBlocking(false);
            server.register(selector, SelectionKey.OP_ACCEPT);
        }
        System.out.printf("java nio: listening on 127.0.0.1:%d, %d port(s), "
                + "Java %s, %s%n", port, ports, Runtime.version(),
                selector.getClass().getSimpleName());
        // One buffer for every phone: the loop serves one phone at a time.
        ByteBuffer buf = ByteBuffer.allocate(128);
        long phones = 0, last = System.nanoTime();
        while (true) {
            selector.select(1000);
            for (SelectionKey key : selector.selectedKeys()) {
                if (key.isAcceptable()) {
                    ServerSocketChannel server = (ServerSocketChannel) key.channel();
                    SocketChannel phone;
                    while ((phone = server.accept()) != null) {
                        phone.configureBlocking(false);
                        phone.register(selector, SelectionKey.OP_READ);
                        phones++;
                    }
                } else if (key.isReadable()) {
                    SocketChannel phone = (SocketChannel) key.channel();
                    buf.clear();
                    int n;
                    try {
                        n = phone.read(buf);
                    } catch (IOException e) {
                        n = -1;
                    }
                    if (n < 0) {
                        key.cancel();
                        phone.close();
                        phones--;
                    } else {
                        // A few bytes to an idle line go out whole; a server
                        // that sends more keeps the rest (chapter 5).
                        buf.flip();
                        phone.write(buf);
                    }
                }
            }
            selector.selectedKeys().clear();
            if (System.nanoTime() - last >= 1_000_000_000L) {
                last = System.nanoTime();
                report(phones);
            }
        }
    }

    static void report(long phones) {
        Runtime rt = Runtime.getRuntime();
        System.out.printf("java nio: phones %d, threads %d; heap used %d KiB%n",
                phones, ManagementFactory.getThreadMXBean().getThreadCount(),
                (rt.totalMemory() - rt.freeMemory()) / 1024);
    }
}
