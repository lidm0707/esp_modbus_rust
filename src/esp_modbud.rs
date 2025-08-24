#![allow(clippy::too_many_arguments)]
#![allow(clippy::unnecessary_cast)] // Add this to suppress unnecessary cast warnings if needed

use esp_idf_hal::{
    self,
    gpio::{AnyIOPin, Pin}, // Keep Pin here for .pin() method
    sys::esp,              // sys::esp ใช้ใน macro esp!
};
use esp_idf_sys::{modbus, EspError};
use std::{ffi::CString, marker::PhantomData, mem, os::raw::c_void, ptr::NonNull};

/// Parity configuration
#[derive(Clone, Copy, Debug)]
pub enum Parity {
    None,
    Even,
    Odd,
}

/// Data bits
#[derive(Clone, Copy, Debug)]
pub enum DataBits {
    Five = 5,
    Six = 6,
    Seven = 7,
    Eight = 8,
}

/// Stop bits
#[derive(Clone, Copy, Debug)]
pub enum StopBits {
    One = 1,
    Two = 2,
}

/// RTU configuration
#[derive(Clone, Copy, Debug)]
pub struct RtuConfig {
    pub baud: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub response_timeout_ms: u32,
}

impl Default for RtuConfig {
    fn default() -> Self {
        Self {
            baud: 9600,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            response_timeout_ms: 5000,
        }
    }
}

/// Descriptor for registers
#[derive(Clone, Debug)]
pub struct RegDesc<'n> {
    pub cid: u16,
    pub name: &'n str,
    pub slave: u8,
    pub reg_type: u8, // MB_PARAM_HOLDING, MB_PARAM_INPUT etc
    pub addr: u16,
    pub count: u16,
    pub dtype: u8,
}

/// Wrapper for Modbus Master RTU
pub struct ModbusMaster<'a> {
    ctx: NonNull<c_void>,
    uart_port: i32,
    _pins: PhantomData<&'a ()>,
    _nosend: PhantomData<*mut ()>,
    name_box: Vec<CString>,
}

impl<'a> ModbusMaster<'a> {
    /// Create Modbus Master RTU instance
    pub fn new_rtu(
        uart_port: i32,
        tx: AnyIOPin,
        rx: AnyIOPin,
        rts: AnyIOPin,
        config: RtuConfig,
    ) -> Result<Self, EspError> {
        // Validate UART port
        if !(0..=2).contains(&uart_port) {
            return Err(EspError::from_infallible::<
                { esp_idf_sys::ESP_ERR_INVALID_ARG },
            >());
        }

        // 1) Create communication info structure
        let parity_c = match config.parity {
            Parity::None => modbus::uart_parity_t_UART_PARITY_DISABLE,
            Parity::Even => modbus::uart_parity_t_UART_PARITY_EVEN,
            Parity::Odd => modbus::uart_parity_t_UART_PARITY_ODD,
        };

        let mut comm: modbus::mb_communication_info_t = unsafe { mem::zeroed() };
        unsafe {
            // Set serial options for RTU mode
            comm.ser_opts.port = uart_port as u32;
            comm.ser_opts.baudrate = config.baud; // Keep as u32
            comm.ser_opts.parity = parity_c;
            comm.ser_opts.data_bits = config.data_bits as u32; // Changed to u32 again
            comm.ser_opts.stop_bits = config.stop_bits as u32; // Changed to u32 again
                                                               // Set mode after setting serial options
            comm.mode = modbus::mb_port_type_t_MB_PORT_SERIAL_MASTER;
        }

        // 2) Create master instance
        let mut raw_ctx: *mut c_void = std::ptr::null_mut();
        esp!(unsafe { modbus::mbc_master_create_serial(&mut comm, &mut raw_ctx) })?;
        let ctx = NonNull::new(raw_ctx)
            .ok_or(EspError::from_infallible::<{ esp_idf_sys::ESP_ERR_NO_MEM }>())?;

        // 3) Set UART pin
        esp!(unsafe {
            modbus::uart_set_pin(
                uart_port as u32, // Changed to u32
                tx.pin(),         // Changed back to .pin()
                rx.pin(),         // Changed back to .pin()
                rts.pin(),        // Changed back to .pin()
                -1,               // CTS ไม่ใช้
            )
        })?;

        // 4) Set response timeout - Temporarily commented out as it's not found in bindings
        // esp!(unsafe { modbus::mbc_master_set_timeout(ctx.as_ptr(), config.response_timeout_ms) })?;

        // 5) Start master
        esp!(unsafe { modbus::mbc_master_start(ctx.as_ptr()) })?;

        Ok(Self {
            ctx,
            uart_port,
            _pins: PhantomData,
            _nosend: PhantomData,
            name_box: Vec::new(),
        })
    }

    /// Set descriptors
    pub fn set_descriptors(&mut self, regs: &[RegDesc<'_>]) -> Result<(), EspError> {
        let mut c_descs: Vec<modbus::mb_parameter_descriptor_t> = Vec::with_capacity(regs.len());

        for r in regs {
            let cstr = CString::new(r.name).unwrap();
            let mut d: modbus::mb_parameter_descriptor_t = unsafe { mem::zeroed() };
            d.cid = r.cid;
            d.param_key = cstr.as_ptr(); // Corrected to *const i8
            d.mb_slave_addr = r.slave; // Corrected field name
            d.mb_param_type = r.reg_type as modbus::mb_param_type_t; // Cast to mb_param_type_t
            d.mb_reg_start = r.addr; // Corrected field name
            d.mb_size = r.count; // mb_size is u16 in C header
            d.param_type = r.dtype as modbus::mb_descr_type_t; // Corrected field name and cast
            d.param_size = modbus::mb_descr_size_t_PARAM_MAX_SIZE; // Placeholder, you might need to map r.dtype to correct size

            self.name_box.push(cstr);
            c_descs.push(d);
        }

        esp!(unsafe {
            modbus::mbc_master_set_descriptor(
                self.ctx.as_ptr(),
                c_descs.as_ptr(),
                c_descs.len() as u16, // Corrected to u16
            )
        })?;

        Ok(())
    }

    /// Read by CID
    pub fn read_by_cid<T>(&self, cid: u16, out: &mut T) -> Result<(), EspError> {
        let mut data_buffer: Vec<u8> = vec![0; mem::size_of::<T>()];
        let mut param_type: u8 = 0;

        esp!(unsafe {
            modbus::mbc_master_get_parameter(
                self.ctx.as_ptr(),
                cid,
                data_buffer.as_mut_ptr(), // Pass as *mut u8
                &mut param_type,          // Pass as *mut u8
            )
        })?;

        // Copy data from buffer to out, assuming T can be safely transmuted
        // This part needs careful handling based on the actual data type
        unsafe {
            std::ptr::copy_nonoverlapping(
                data_buffer.as_ptr(),
                out as *mut T as *mut u8,
                mem::size_of::<T>(),
            );
        }
        Ok(())
    }

    /// Write by CID
    pub fn write_by_cid<T>(&self, cid: u16, val: &T) -> Result<(), EspError> {
        let mut data_buffer: Vec<u8> = vec![0; mem::size_of::<T>()];
        let mut param_type: u8 = 0;

        // Copy data from val to buffer
        unsafe {
            std::ptr::copy_nonoverlapping(
                val as *const T as *const u8,
                data_buffer.as_mut_ptr(),
                mem::size_of::<T>(),
            );
        }

        esp!(unsafe {
            modbus::mbc_master_set_parameter(
                self.ctx.as_ptr(),
                cid,
                data_buffer.as_mut_ptr(), // Pass as *mut u8
                &mut param_type,          // Pass as *mut u8
            )
        })?;

        Ok(())
    }
}

impl Drop for ModbusMaster<'_> {
    fn drop(&mut self) {
        unsafe {
            // Stop the Modbus master stack
            let _ = esp!(modbus::mbc_master_stop(self.ctx.as_ptr()));

            // Delete the Modbus master context
            let _ = esp!(modbus::mbc_master_delete(self.ctx.as_ptr())); // Corrected function name
        }
    }
}
