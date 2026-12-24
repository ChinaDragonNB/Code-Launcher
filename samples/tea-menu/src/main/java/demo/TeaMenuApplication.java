package demo;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.web.bind.annotation.*;

@SpringBootApplication
@RestController
public class TeaMenuApplication {
    public static void main(String[] args) {
        System.setProperty("server.address", "127.0.0.1");
        System.setProperty("server.port", "18080");
        SpringApplication.run(TeaMenuApplication.class, args);
    }

    @GetMapping(value = "/", produces = "text/plain;charset=UTF-8")
    public String index() {
        return "今日茶单：桂花乌龙、茉莉绿茶、蜜桃红茶。";
    }
}
