//! Calls to audio services on this PC, as their own client libraries make them.
//! Any program could claim a service's endpoint, so Windows is asked to refuse a
//! server that runs as another account than the service does, and to let the
//! server see who is calling without being able to act as it.
//!
//! Requests are laid out by hand: the usual RPC helpers report a failed call as a
//! structured exception, which Rust cannot catch. Local calls have no timeout, so
//! keep them off the window's thread.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::System::Com::{RPC_C_AUTHN_LEVEL_PKT_PRIVACY, RPC_C_IMP_LEVEL_IDENTIFY};
use windows::Win32::System::Rpc::{
    I_RpcFreeBuffer, I_RpcGetBuffer, I_RpcSendReceive, RpcBindingFree,
    RpcBindingFromStringBindingW, RpcBindingSetAuthInfoExW, RpcEpResolveBinding,
    RPC_CLIENT_INTERFACE, RPC_C_AUTHN_WINNT, RPC_C_QOS_CAPABILITIES_MUTUAL_AUTH,
    RPC_C_QOS_IDENTITY_STATIC, RPC_C_SECURITY_QOS_VERSION_3, RPC_MESSAGE, RPC_SECURITY_QOS_V3_W,
    RPC_STATUS, RPC_SYNTAX_IDENTIFIER, RPC_S_OK, RPC_VERSION,
};

use crate::account::Sid;

/// Whom a service runs as.
pub enum Account {
    System,
    /// The same user as this process. So may any of the user's programs, so do not
    /// send such a service secrets or trust what it says.
    User,
}

pub struct Service {
    /// For messages.
    name: &'static str,
    account: Account,
    /// `None` if the service gets another endpoint each time; Windows knows it.
    address: Option<PCWSTR>,
    interface: RPC_CLIENT_INTERFACE,
}

// SAFETY: it is never written to, and its pointers are null or to constants.
unsafe impl Sync for Service {}

impl Service {
    pub const fn new(
        name: &'static str,
        account: Account,
        address: Option<PCWSTR>,
        interface: u128,
        (major, minor): (u16, u16),
    ) -> Self {
        Self {
            name,
            account,
            address,
            interface: RPC_CLIENT_INTERFACE {
                Length: size_of::<RPC_CLIENT_INTERFACE>() as u32,
                InterfaceId: syntax(interface, major, minor),
                // The 32-bit wire format, which 64-bit programs speak too.
                TransferSyntax: syntax(0x8a885d04_1ceb_11c9_9fe8_08002b104860, 2, 0),
                DispatchTable: null_mut(),
                RpcProtseqEndpointCount: 0,
                RpcProtseqEndpoint: null_mut(),
                Reserved: 0,
                InterpreterInfo: null_mut(),
                Flags: 0,
            },
        }
    }

    fn check(&self, status: RPC_STATUS) -> Result<(), String> {
        if status == RPC_S_OK {
            Ok(())
        } else {
            let (name, status) = (self.name, status.0);
            Err(format!(
                "The {name} service cannot be used (error {status})."
            ))
        }
    }

    pub fn bad_reply(&self) -> String {
        format!("The {} service sent an unexpected reply.", self.name)
    }

    /// The bytes at `at` in a reply.
    pub fn field<const N: usize>(&self, reply: &[u8], at: usize) -> Result<[u8; N], String> {
        reply
            .get(at..)
            .and_then(|rest| rest.first_chunk())
            .copied()
            .ok_or_else(|| self.bad_reply())
    }
}

const fn syntax(id: u128, major: u16, minor: u16) -> RPC_SYNTAX_IDENTIFIER {
    RPC_SYNTAX_IDENTIFIER {
        SyntaxGUID: GUID::from_u128(id),
        SyntaxVersion: RPC_VERSION {
            MajorVersion: major,
            MinorVersion: minor,
        },
    }
}

/// Text as the services take it: buffer size, offset and length in characters,
/// then the characters with a closing null.
pub fn string(text: &str) -> Vec<u8> {
    let characters: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let length = (characters.len() as u32).to_le_bytes();
    let mut bytes = [length, [0; 4], length].concat();
    bytes.extend(characters.iter().flat_map(|c| c.to_le_bytes()));
    bytes
}

/// Pads a request to a multiple of `bytes`, where its next value starts.
pub fn align(request: &mut Vec<u8>, bytes: usize) {
    request.resize(request.len().next_multiple_of(bytes), 0);
}

/// An open context in a service. Dropping it calls `close`, if there is one.
pub struct Session {
    binding: Binding,
    context: [u8; 20],
    close: Option<u32>,
}

impl Session {
    /// `open` and `close` are the numbers of the procedures for that.
    pub fn open(
        service: &'static Service,
        open: u32,
        close: Option<u32>,
        arguments: &[u8],
    ) -> Result<Self, String> {
        let binding = Binding::new(service)?;
        let context = service.field(&binding.call(open, arguments)?, 0)?;
        if context == [0; 20] {
            return Err(service.bad_reply());
        }
        Ok(Self {
            binding,
            context,
            close,
        })
    }

    pub fn call(&self, procedure: u32, arguments: &[u8]) -> Result<Vec<u8>, String> {
        self.binding
            .call(procedure, &[&self.context, arguments].concat())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(close) = self.close {
            let _ = self.binding.call(close, &self.context);
        }
    }
}

struct Binding {
    service: &'static Service,
    handle: *mut c_void,
}

impl Binding {
    fn new(service: &'static Service) -> Result<Self, String> {
        let address = service.address.unwrap_or(w!("ncalrpc:"));
        let mut handle = null_mut();
        // SAFETY: both pointers are valid for the call.
        service.check(unsafe { RpcBindingFromStringBindingW(address, &mut handle) })?;
        let binding = Self { service, handle };
        if service.address.is_none() {
            // SAFETY: the binding is live, and the interface is a static.
            service.check(unsafe {
                RpcEpResolveBinding(binding.handle, (&raw const service.interface).cast())
            })?;
        }

        let mut account = match service.account {
            Account::System => Sid::system(),
            Account::User => Sid::user().map_err(|err| err.message())?,
        };
        let security = RPC_SECURITY_QOS_V3_W {
            Version: RPC_C_SECURITY_QOS_VERSION_3 as u32,
            Capabilities: RPC_C_QOS_CAPABILITIES_MUTUAL_AUTH,
            IdentityTracking: RPC_C_QOS_IDENTITY_STATIC,
            ImpersonationType: RPC_C_IMP_LEVEL_IDENTIFY,
            Sid: account.pointer().0,
            ..Default::default()
        };
        // SAFETY: the binding is live, and `security` starts with the fields of
        // the older structure its version number tells apart.
        service.check(unsafe {
            RpcBindingSetAuthInfoExW(
                binding.handle,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_PKT_PRIVACY.0,
                RPC_C_AUTHN_WINNT,
                None,
                0,
                Some((&raw const security).cast()),
            )
        })?;
        Ok(binding)
    }

    fn call(&self, procedure: u32, request: &[u8]) -> Result<Vec<u8>, String> {
        /// Little-endian integers, ASCII and IEEE floating point.
        const LOCAL_DATA: u32 = 0x10;
        /// Set by Windows' own client code in every procedure number.
        const FLAGS_VALID: u32 = 0x8000;

        let mut message = RPC_MESSAGE {
            Handle: self.handle,
            DataRepresentation: LOCAL_DATA,
            BufferLength: request.len().next_multiple_of(4) as u32,
            ProcNum: procedure | FLAGS_VALID,
            RpcInterfaceInformation: (&raw const self.service.interface).cast_mut().cast(),
            ..Default::default()
        };
        // SAFETY: Windows provides a buffer of at least the length asked for, and
        // replaces it with the reply and its length. It frees the buffer itself
        // if the call fails.
        unsafe {
            self.service.check(I_RpcGetBuffer(&mut message))?;
            message
                .Buffer
                .cast::<u8>()
                .copy_from_nonoverlapping(request.as_ptr(), request.len());
            message.BufferLength = request.len() as u32;
            self.service.check(I_RpcSendReceive(&mut message))?;
            let reply = if message.Buffer.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(message.Buffer.cast(), message.BufferLength as usize)
                    .to_vec()
            };
            let _ = I_RpcFreeBuffer(&mut message);
            Ok(reply)
        }
    }
}

impl Drop for Binding {
    fn drop(&mut self) {
        // SAFETY: the handle is live and not used again.
        let _ = unsafe { RpcBindingFree(&mut self.handle) };
    }
}
