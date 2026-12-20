// Compares two pictures pixel by pixel: java Compare.java a.png b.png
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
        int differ = 0, most = 0;
        for (int y = 0; y < a.getHeight(); y++) for (int x = 0; x < a.getWidth(); x++) {
            int p = a.getRGB(x, y), q = b.getRGB(x, y);
            if (p == q) continue;
            differ++;
            for (int s = 0; s < 32; s += 8) most = Math.max(most, Math.abs(((p >>> s) & 255) - ((q >>> s) & 255)));
            if (differ <= 5) System.out.printf("%d,%d: %08x %08x%n", x, y, p, q);
        }
        System.out.println(differ == 0 ? "same " + a.getWidth() + "x" + a.getHeight() : differ + " pixels differ, by up to " + most);
    }
}
