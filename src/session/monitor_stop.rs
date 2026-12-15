use std::{fs::File, io};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Immediate,
    AfterRun,
}

impl Request {
    #[cfg(unix)]
    pub fn read(file: &File) -> io::Result<Option<Self>> {
        use std::os::unix::fs::FileExt;

        let mut byte = [0];
        Ok(match file.read_at(&mut byte, 0)? {
            0 => None,
            _ if byte == [0] => None,
            _ if byte == [b'2'] => Some(Self::AfterRun),
            _ => Some(Self::Immediate),
        })
    }

    #[cfg(not(unix))]
    pub fn read(file: &File) -> io::Result<Option<Self>> {
        Ok((file.metadata()?.len() != 0).then_some(Self::Immediate))
    }

    #[cfg(unix)]
    pub fn write(self, file: &File) -> io::Result<()> {
        use std::os::unix::fs::FileExt;

        if self == Self::Immediate || Self::read(file)? != Some(Self::Immediate) {
            file.write_all_at(
                &[match self {
                    Self::Immediate => b'1',
                    Self::AfterRun => b'2',
                }],
                0,
            )?;
        }
        Ok(())
    }
}

pub const BEFORE_DEPARTURE: &str = "出撃前に停止しました";
pub const AFTER_RESULTS: &str = "この周回の終了後に停止しました";
