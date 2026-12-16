// The referee for chapter 14: Netty, the shortest echo server we could write
// with it. A boss group of one loop takes new phones; a worker group of
// loops (Netty's default: two for each core) serves them. Each phone's
// bytes come in a buffer from Netty's pool and go back out in the same one.
//
//   java -cp 'JARS:OUT' NettyEcho epoll|nio [PORT [PORTS [LOOPS]]]
//                                   (127.0.0.1, 10000, 1 port, Netty's choice)
//
// epoll is Netty's own transport on Linux's epoll (the native jar); nio is
// Java's NIO Selector, chapter 13's. Once a second it prints what it holds.
// It uses the classes Netty 4.1 and 4.2 both have, so one file builds
// against either.
import io.netty.bootstrap.ServerBootstrap;
import io.netty.buffer.ByteBufAllocator;
import io.netty.buffer.ByteBufAllocatorMetricProvider;
import io.netty.channel.*;
import io.netty.channel.epoll.*;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import java.util.concurrent.atomic.AtomicLong;

public class NettyEcho {
    static final AtomicLong phones = new AtomicLong();

    // One handler for every phone: what comes in goes back out.
    @ChannelHandler.Sharable
    static class Echo extends ChannelInboundHandlerAdapter {
        public void channelActive(ChannelHandlerContext ctx) {
            phones.incrementAndGet();
        }
        public void channelInactive(ChannelHandlerContext ctx) {
            phones.decrementAndGet();
        }
        public void channelRead(ChannelHandlerContext ctx, Object msg) {
            ctx.write(msg); // the buffer goes back to the pool once sent
        }
        public void channelReadComplete(ChannelHandlerContext ctx) {
            ctx.flush(); // one write for all that this read brought
        }
        public void exceptionCaught(ChannelHandlerContext ctx, Throwable e) {
            ctx.close(); // a phone that went away
        }
    }

    public static void main(String[] args) throws Exception {
        boolean epoll = args.length > 0 && args[0].equals("epoll");
        int port = args.length > 1 ? Integer.parseInt(args[1]) : 10000;
        int ports = args.length > 2 ? Integer.parseInt(args[2]) : 1;
        // Chapter 15: the number of worker loops (0, the default: Netty's
        // own choice, two for each core Java sees).
        int loops = args.length > 3 ? Integer.parseInt(args[3]) : 0;
        EventLoopGroup boss = epoll ? new EpollEventLoopGroup(1)
                : new NioEventLoopGroup(1);
        EventLoopGroup workers = epoll ? new EpollEventLoopGroup(loops)
                : new NioEventLoopGroup(loops);
        ServerBootstrap b = new ServerBootstrap().group(boss, workers)
                .channel(epoll ? EpollServerSocketChannel.class
                        : NioServerSocketChannel.class)
                .option(ChannelOption.SO_REUSEADDR, true) // as Rust and Java do
                .childHandler(new Echo());
        for (int k = 0; k < ports; k++) {
            b.bind("127.0.0.1", port + k).sync();
        }
        System.out.printf("netty %s: listening on 127.0.0.1:%d, %d port(s), "
                + "%s, Java %s%n", epoll ? "epoll" : "nio", port, ports,
                ServerBootstrap.class.getPackage().getImplementationVersion(),
                Runtime.version());
        report(epoll ? "epoll" : "nio");
    }

    static void report(String name) throws InterruptedException {
        while (true) {
            Thread.sleep(1000);
            Runtime rt = Runtime.getRuntime();
            var pool = ((ByteBufAllocatorMetricProvider) ByteBufAllocator.DEFAULT)
                    .metric();
            System.out.printf("netty %s: phones %d, threads %d; heap used %d "
                    + "KiB; buffers held: %d KiB outside the heap, %d KiB in "
                    + "it%n", name, phones.get(), Thread.activeCount(),
                    (rt.totalMemory() - rt.freeMemory()) / 1024,
                    pool.usedDirectMemory() / 1024,
                    pool.usedHeapMemory() / 1024);
        }
    }
}
