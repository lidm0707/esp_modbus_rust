use esp_idf_hal::gpio::AnyIOPin;
use esp_idf_svc::log::EspLogger;
use esp_modbus_rust::esp_modbud::{self, DataBits, Parity, RegDesc, RtuConfig, StopBits}; // ต้องอ้างอิงถึงโมดูล esp_modbud

fn main() -> anyhow::Result<()> {
    // It is necessary to call this function once. Otherwise some patches to the runtime
    // implemented by esp-idf-sys might not link properly. See https://github.com/esp-rs/esp-idf-template/issues/71
    esp_idf_svc::sys::link_patches();

    // Bind the log crate to the ESP Logging facilities
    EspLogger::initialize_default();

    log::info!("Hello, Modbus Master!");

    // =========================================================================
    // 1. กำหนดค่าคอนฟิกูเรชันสำหรับ Modbus RTU
    // =========================================================================
    let rtu_config = RtuConfig {
        baud: 115200,               // Baud rate สำหรับ UART
        data_bits: DataBits::Eight, // 8 data bits
        parity: Parity::None,       // No parity
        stop_bits: StopBits::One,   // 1 stop bit
        response_timeout_ms: 1000,  // Timeout 1 วินาทีสำหรับการตอบกลับจาก slave
    };

    // =========================================================================
    // 2. กำหนดขา GPIO สำหรับ UART และ RTS
    // =========================================================================
    // *** สำคัญ: คุณต้องเปลี่ยนหมายเลขขา GPIO ให้ตรงกับ ESP32 และฮาร์ดแวร์ของคุณ ***
    let tx_pin = unsafe { AnyIOPin::new(4) }; // ตัวอย่าง: GPIO 4 เป็น TX
    let rx_pin = unsafe { AnyIOPin::new(5) }; // ตัวอย่าง: GPIO 5 เป็น RX
    let rts_pin = unsafe { AnyIOPin::new(6) }; // ตัวอย่าง: GPIO 6 เป็น RTS (สำหรับควบคุม DE/RE ของ RS485 transceiver)

    // =========================================================================
    // 3. สร้าง Modbus Master RTU instance
    // =========================================================================
    // *** สำคัญ: เปลี่ยนหมายเลข UART port ให้ถูกต้อง (เช่น 1, 2) ***
    let mut master = esp_modbud::ModbusMaster::new_rtu(
        2, // UART port ที่จะใช้งาน (เช่น UART2)
        tx_pin, rx_pin, rts_pin, rtu_config,
    )?;

    log::info!("Modbus Master RTU created and started on UART port {}", 2);

    // =========================================================================
    // 4. กำหนด Descriptors สำหรับ Registers ที่จะสื่อสาร
    // =========================================================================
    // Descriptor แต่ละตัวจะบอก Modbus Master ว่าจะสื่อสารกับ register ตัวไหนของ slave
    // *** สำคัญ: คุณต้องปรับข้อมูลใน RegDesc เหล่านี้ให้ตรงกับ Modbus slave device ของคุณ ***

    // ตัวอย่าง: Holding Register (อ่าน/เขียนได้) สำหรับค่าอุณหภูมิ (u16)
    let holding_temp_desc = RegDesc {
        cid: 1, // Characteristic ID: ใช้เพื่ออ้างอิงถึง register นี้ใน Rust
        name: "device_temperature",
        slave: 1, // Modbus Slave ID (Unit ID)
        reg_type: esp_idf_sys::modbus::mb_param_type_t_MB_PARAM_HOLDING as u8, // ประเภทของ Modbus register
        addr: 0x0001, // Modbus register address (0-based)
        count: 1,     // จำนวน Modbus registers (1 register = 2 bytes)
        dtype: esp_idf_sys::modbus::mb_descr_type_t_PARAM_TYPE_U16 as u8, // ประเภทข้อมูลใน Rust (u16)
    };

    // ตัวอย่าง: Input Register (อ่านได้อย่างเดียว) สำหรับค่าความดัน (f32)
    let input_pressure_desc = RegDesc {
        cid: 2, // Characteristic ID
        name: "device_pressure",
        slave: 1, // Modbus Slave ID
        reg_type: esp_idf_sys::modbus::mb_param_type_t_MB_PARAM_INPUT as u8, // ประเภทของ Modbus register
        addr: 0x0002, // Modbus register address
        count: 2,     // จำนวน Modbus registers (2 registers = 4 bytes สำหรับ f32)
        dtype: esp_idf_sys::modbus::mb_descr_type_t_PARAM_TYPE_FLOAT as u8, // ประเภทข้อมูลใน Rust (f32)
    };

    let descriptors = [holding_temp_desc, input_pressure_desc];
    master.set_descriptors(&descriptors)?;
    log::info!(
        "Modbus Descriptors set for {} registers.",
        descriptors.len()
    );

    // =========================================================================
    // 5. ตัวอย่างการสื่อสาร Modbus (อ่านและเขียน)
    // =========================================================================

    // 5.1 เขียนค่าไปยัง Holding Register (ใช้ CID 1)
    let write_temp_value: u16 = 2550; // ตัวอย่าง: อุณหภูมิ 25.50 (ถ้า scale 100)
    master.write_by_cid(1, &write_temp_value)?;
    log::info!(
        "Wrote {} to Holding Register (CID: 1, Address: 0x0001)",
        write_temp_value
    );

    // 5.2 อ่านค่าจาก Holding Register (ใช้ CID 1)
    let mut read_temp_value: u16 = 0;
    master.read_by_cid(1, &mut read_temp_value)?;
    log::info!(
        "Read {} from Holding Register (CID: 1, Address: 0x0001)",
        read_temp_value
    );

    // 5.3 อ่านค่าจาก Input Register (ใช้ CID 2)
    let mut read_pressure_value: f32 = 0.0;
    master.read_by_cid(2, &mut read_pressure_value)?;
    log::info!(
        "Read {} from Input Register (CID: 2, Address: 0x0002)",
        read_pressure_value
    );

    log::info!("Modbus communication example finished successfully.");

    Ok(())
}
