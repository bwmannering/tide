//! The part of `native-tls` that websockets call. Asked for a secure connection, it always refuses.

use std::convert::Infallible;
use std::fmt;
use std::io::{self, Read, Write};
use std::marker::PhantomData;

#[derive(Debug)]
pub struct Error(());

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("this program makes no secure connections")
    }
}

impl std::error::Error for Error {}

pub enum HandshakeError<S> {
    Failure(Error),
    WouldBlock(TlsStream<S>),
}

/// There never is one.
#[derive(Debug)]
pub struct TlsStream<S>(Infallible, PhantomData<S>);

impl<S> TlsStream<S> {
    pub fn get_ref(&self) -> &S {
        match self.0 {}
    }

    pub fn get_mut(&mut self) -> &mut S {
        match self.0 {}
    }
}

impl<S> Read for TlsStream<S> {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        match self.0 {}
    }
}

impl<S> Write for TlsStream<S> {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        match self.0 {}
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.0 {}
    }
}

#[derive(Clone)]
pub struct TlsConnector(());

impl TlsConnector {
    pub fn new() -> Result<TlsConnector, Error> {
        Err(Error(()))
    }

    pub fn connect<S>(&self, _domain: &str, _stream: S) -> Result<TlsStream<S>, HandshakeError<S>> {
        Err(HandshakeError::Failure(Error(())))
    }
}
