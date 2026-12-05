use std::io;

use zstd::stream::raw::{Decoder, Encoder, InBuffer, Operation, OutBuffer};

const CHUNK: usize = 64 * 1024;
const LEVEL: i32 = 1;

pub struct GatewayTranscoder {
    decoder: Decoder<'static>,
    encoder: Encoder<'static>,
    chunk: Vec<u8>,
}

impl GatewayTranscoder {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            decoder: Decoder::new()?,
            encoder: Encoder::new(LEVEL)?,
            chunk: vec![0; CHUNK],
        })
    }

    pub fn decode(&mut self, frame: &[u8]) -> io::Result<Vec<u8>> {
        let mut input = InBuffer::around(frame);
        let mut decoded = Vec::new();
        loop {
            let mut output = OutBuffer::around(&mut self.chunk[..]);
            self.decoder.run(&mut input, &mut output)?;
            let written = output.pos();
            decoded.extend_from_slice(&self.chunk[..written]);
            if input.pos() == frame.len() && written < CHUNK {
                return Ok(decoded);
            }
        }
    }

    pub fn encode(&mut self, text: &[u8]) -> io::Result<Vec<u8>> {
        let mut input = InBuffer::around(text);
        let mut encoded = Vec::new();
        while input.pos() < text.len() {
            let mut output = OutBuffer::around(&mut self.chunk[..]);
            self.encoder.run(&mut input, &mut output)?;
            let written = output.pos();
            encoded.extend_from_slice(&self.chunk[..written]);
        }
        loop {
            let mut output = OutBuffer::around(&mut self.chunk[..]);
            let remaining = self.encoder.flush(&mut output)?;
            let written = output.pos();
            encoded.extend_from_slice(&self.chunk[..written]);
            if remaining == 0 {
                return Ok(encoded);
            }
        }
    }

    pub fn transcode(&mut self, frame: &[u8], process: impl FnOnce(String) -> String) -> io::Result<Vec<u8>> {
        let decoded = self.decode(frame)?;
        let text = String::from_utf8(decoded).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        self.encode(process(text).as_bytes())
    }
}
