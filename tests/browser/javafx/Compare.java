// Compares two pictures pixel by pixel: java Compare.java a.png b.png [most]
// With most, pictures drawn differently (a GPU's and software's) are "close" if no more than 1% of the pixels differ by more than
// most in a channel.
import java.awt.image.BufferedImage;
import java.io.File;
import javax.imageio.ImageIO;

public class Compare {
    public static void main(String[] args) throws Exception {
        BufferedImage a = ImageIO.read(new File(args[0])), b = ImageIO.read(new File(args[1]));
        if (a.getWidth() != b.getWidth() || a.getHeight() != b.getHeight()) {
            System.out.println("sizes " + a.getWidth() + "x" + a.getHeight() + " and " + b.getWidth() + "x" + b.getHeight());
            return;
        }
        int differ = 0, most = 0, far = 0, tolerance = args.length > 2 ? Integer.parseInt(args[2]) : -1;
        for (int y = 0; y < a.getHeight(); y++) for (int x = 0; x < a.getWidth(); x++) {
            int p = a.getRGB(x, y), q = b.getRGB(x, y);
            if (p == q) continue;
            differ++;
            int by = 0;
            for (int s = 0; s < 32; s += 8) by = Math.max(by, Math.abs(((p >>> s) & 255) - ((q >>> s) & 255)));
            most = Math.max(most, by);
            if (by > tolerance) far++;
            if (tolerance < 0 && differ <= 5) System.out.printf("%d,%d: %08x %08x%n", x, y, p, q);
        }
        if (tolerance >= 0 && far * 100 <= a.getWidth() * a.getHeight()) {
            System.out.println("close " + a.getWidth() + "x" + a.getHeight());
        } else {
            System.out.println(differ == 0 ? "same " + a.getWidth() + "x" + a.getHeight() : differ + " pixels differ, by up to " + most + (tolerance >= 0 ? ", " + far + " by more than " + tolerance : ""));
        }
    }
}
