use nusb::transfer::{Buffer, Bulk, Direction, In, Out};
use nusb::{Device, Endpoint, Interface, MaybeFuture};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::LazyLock;
use std::time::Duration;
use vellum_domain::{Book, DeviceBookInfo, NamingTemplate, VellumError, VellumResult};

pub const MTP_SENTINEL: &str = "mtp://kindle";

const AMAZON_VENDOR_ID: u16 = 0x1949;
const MTP_TIMEOUT: Duration = Duration::from_secs(30);
const USB_READ_CHUNK: usize = 64 * 1024;
const USB_WRITE_CHUNK: usize = 64 * 1024;

// MTP/PTP container types
const CONTAINER_COMMAND: u16 = 1;
const CONTAINER_DATA: u16 = 2;
const CONTAINER_RESPONSE: u16 = 3;

// MTP/PTP operation codes
const OP_OPEN_SESSION: u16 = 0x1002;
const OP_CLOSE_SESSION: u16 = 0x1003;
const OP_GET_STORAGE_IDS: u16 = 0x1004;
const OP_GET_OBJECT_HANDLES: u16 = 0x1007;
const OP_GET_OBJECT_INFO: u16 = 0x1008;
const OP_GET_OBJECT: u16 = 0x1009;
const OP_SEND_OBJECT_INFO: u16 = 0x100C;
const OP_SEND_OBJECT: u16 = 0x100D;
const OP_DELETE_OBJECT: u16 = 0x100B;

// MTP/PTP response codes
const RESP_OK: u16 = 0x2001;
const RESP_SESSION_ALREADY_OPEN: u16 = 0x201E;

// MTP/PTP object format codes
const FMT_ASSOCIATION: u16 = 0x3001; // Folder
const FMT_UNDEFINED: u16 = 0x3000; // Generic file

const ROOT_PARENT: u32 = 0xFFFF_FFFF;

/// Work sent to the MTP worker thread, which alone owns the USB session.
type MtpJob = Box<dyn FnOnce(&mut Option<MtpSession>) + Send>;

/// The MTP session lives on one dedicated thread: operations are queued to it instead of
/// holding a global lock for the whole length of a transfer, so detection and the UI never
/// wait on a running transfer.
struct MtpWorker {
    jobs: mpsc::Sender<MtpJob>,
    /// True while a session is open (a Kindle is attached and claimed by Vellum).
    session_open: AtomicBool,
}

static MTP_WORKER: LazyLock<MtpWorker> = LazyLock::new(|| {
    let (jobs, queue) = mpsc::channel::<MtpJob>();
    let spawned = std::thread::Builder::new()
        .name("vellum-mtp".to_string())
        .spawn(move || {
            let mut session: Option<MtpSession> = None;
            for job in queue {
                job(&mut session);
                MTP_WORKER
                    .session_open
                    .store(session.is_some(), Ordering::SeqCst);
            }
        });
    if let Err(e) = spawned {
        tracing::error!("Thread MTP non démarré : {e}");
    }
    MtpWorker {
        jobs,
        session_open: AtomicBool::new(false),
    }
});

/// Runs `job` on the MTP worker thread and waits for its result.
fn run_on_worker<T: Send + 'static>(
    job: impl FnOnce(&mut Option<MtpSession>) -> VellumResult<T> + Send + 'static,
) -> VellumResult<T> {
    let (reply_tx, reply_rx) = mpsc::channel();
    MTP_WORKER
        .jobs
        .send(Box::new(move |session| {
            let _ = reply_tx.send(job(session));
        }))
        .map_err(|_| VellumError::Plugin("Thread MTP arrêté".to_string()))?;
    reply_rx
        .recv()
        .map_err(|_| VellumError::Plugin("Thread MTP interrompu".to_string()))?
}

pub fn is_mtp_mount(mount: &Path) -> bool {
    mount == Path::new(MTP_SENTINEL)
}

/// Non-intrusive USB check for an Amazon Kindle device (does not claim or open MTP).
pub fn is_kindle_usb_connected() -> bool {
    // Lock-free: never waits for a transfer running on the MTP thread
    if MTP_WORKER.session_open.load(Ordering::SeqCst) {
        return true;
    }
    let Ok(devs) = nusb::list_devices().wait() else {
        return false;
    };
    for dev in devs {
        let is_amazon = dev.vendor_id() == AMAZON_VENDOR_ID;
        let is_kindle_name = dev
            .product_string()
            .is_some_and(|s| s.to_lowercase().contains("kindle"));
        if is_amazon || is_kindle_name {
            return true;
        }
    }
    false
}

/// Closes the persistent MTP session cleanly (e.g. when user clicks Eject).
pub fn eject_mtp_session() -> VellumResult<()> {
    run_on_worker(|session| {
        if let Some(mut sess) = session.take() {
            sess.close_session()?;
        }
        Ok(())
    })
}

struct MtpSession {
    _device: Device,
    _interface: Interface,
    ep_out: Endpoint<Bulk, Out>,
    ep_in: Endpoint<Bulk, In>,
    max_packet_out: usize,
    tx_id: u32,
    storage_id: u32,
    docs_handle: Option<u32>,
    folder_cache: HashMap<(u32, String), u32>,
    file_handle_cache: HashMap<PathBuf, u32>,
}

impl MtpSession {
    fn open() -> VellumResult<Self> {
        let devs = nusb::list_devices()
            .wait()
            .map_err(|e| VellumError::Plugin(format!("Erreur énumération USB: {e}")))?;

        let dev_info = devs
            .into_iter()
            .find(|d| {
                d.vendor_id() == AMAZON_VENDOR_ID
                    || d.product_string()
                        .is_some_and(|s| s.to_lowercase().contains("kindle"))
            })
            .ok_or_else(|| {
                VellumError::NotFound("Aucun Kindle détecté sur le bus USB.".to_string())
            })?;

        let device = dev_info
            .open()
            .wait()
            .map_err(|e| VellumError::Plugin(format!("Impossible d'ouvrir le Kindle USB: {e}")))?;

        let cfg = device.active_configuration().map_err(|e| {
            VellumError::Plugin(format!("Configuration USB Kindle introuvable: {e}"))
        })?;

        let mut target_iface: Option<u8> = None;
        let mut in_addr: Option<u8> = None;
        let mut out_addr: Option<u8> = None;
        let mut max_pkt_out: usize = 512;

        for iface in cfg.interfaces() {
            for alt in iface.alt_settings() {
                let mut ep_in = None;
                let mut ep_out = None;
                let mut pkt_out = 512usize;
                for ep in alt.endpoints() {
                    if ep.transfer_type() == nusb::descriptors::TransferType::Bulk {
                        match ep.direction() {
                            Direction::In => ep_in = Some(ep.address()),
                            Direction::Out => {
                                ep_out = Some(ep.address());
                                pkt_out = ep.max_packet_size().max(64);
                            }
                        }
                    }
                }
                if let (Some(i), Some(o)) = (ep_in, ep_out) {
                    let is_mtp_class = alt.class() == 6;
                    if is_mtp_class || target_iface.is_none() {
                        target_iface = Some(iface.interface_number());
                        in_addr = Some(i);
                        out_addr = Some(o);
                        max_pkt_out = pkt_out;
                        if is_mtp_class {
                            break;
                        }
                    }
                }
            }
            if target_iface.is_some() {
                break;
            }
        }

        let (Some(iface_num), Some(in_ep), Some(out_ep)) = (target_iface, in_addr, out_addr) else {
            return Err(VellumError::Plugin(
                "Interface MTP Bulk introuvable sur le Kindle.".to_string(),
            ));
        };

        let interface = device.claim_interface(iface_num).wait().map_err(|e| {
            VellumError::Plugin(format!(
                "Interface USB Kindle déjà utilisée (fermez Calibre/OpenMTP) : {e}"
            ))
        })?;

        let ep_out = interface
            .endpoint::<Bulk, Out>(out_ep)
            .map_err(|e| VellumError::Plugin(format!("Endpoint Bulk OUT invalide: {e}")))?;
        let ep_in = interface
            .endpoint::<Bulk, In>(in_ep)
            .map_err(|e| VellumError::Plugin(format!("Endpoint Bulk IN invalide: {e}")))?;

        let mut sess = Self {
            _device: device,
            _interface: interface,
            ep_out,
            ep_in,
            max_packet_out: max_pkt_out,
            tx_id: 0,
            storage_id: 0x0001_0001,
            docs_handle: None,
            folder_cache: HashMap::new(),
            file_handle_cache: HashMap::new(),
        };

        sess.open_session()?;
        let storages = sess.get_storage_ids()?;
        if let Some(&first) = storages.first() {
            sess.storage_id = first;
        }
        Ok(sess)
    }

    fn next_tx(&mut self) -> u32 {
        self.tx_id = self.tx_id.wrapping_add(1);
        if self.tx_id == 0 {
            self.tx_id = 1;
        }
        self.tx_id
    }

    fn write_bulk(&mut self, data: &[u8]) -> VellumResult<()> {
        for chunk in data.chunks(USB_WRITE_CHUNK) {
            let comp = self
                .ep_out
                .transfer_blocking(Buffer::from(chunk.to_vec()), MTP_TIMEOUT);
            comp.status
                .map_err(|e| VellumError::Plugin(format!("Erreur écriture USB MTP: {e}")))?;
        }
        if !data.is_empty() && data.len().is_multiple_of(self.max_packet_out) {
            // Send Zero-Length Packet (ZLP) when transfer is an exact multiple of max packet size
            let comp = self.ep_out.transfer_blocking(Buffer::new(0), MTP_TIMEOUT);
            comp.status
                .map_err(|e| VellumError::Plugin(format!("Erreur écriture ZLP MTP: {e}")))?;
        }
        Ok(())
    }

    fn read_container(&mut self) -> VellumResult<(u16, u16, u32, Vec<u8>)> {
        let mut raw = Vec::new();
        let mut expected_len: Option<usize> = None;

        loop {
            let comp = self
                .ep_in
                .transfer_blocking(Buffer::new(USB_READ_CHUNK), MTP_TIMEOUT);
            comp.status
                .map_err(|e| VellumError::Plugin(format!("Erreur lecture USB MTP: {e}")))?;
            let chunk = &comp.buffer[..comp.actual_len];
            if chunk.is_empty() {
                break;
            }
            raw.extend_from_slice(chunk);
            if expected_len.is_none() && raw.len() >= 12 {
                let len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
                expected_len = Some(len);
            }
            if let Some(exp) = expected_len {
                if raw.len() >= exp {
                    raw.truncate(exp);
                    break;
                }
            }
        }

        if raw.len() < 12 {
            return Err(VellumError::Plugin(
                "Réponse MTP incomplète (< 12 octets).".to_string(),
            ));
        }

        let ctype = u16::from_le_bytes([raw[4], raw[5]]);
        let code = u16::from_le_bytes([raw[6], raw[7]]);
        let tx = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
        let payload = raw[12..].to_vec();
        Ok((ctype, code, tx, payload))
    }

    fn send_command(&mut self, op: u16, params: &[u32]) -> VellumResult<u32> {
        let tx = self.next_tx();
        let pkt = encode_container(CONTAINER_COMMAND, op, tx, params, &[]);
        self.write_bulk(&pkt)?;
        Ok(tx)
    }

    fn send_data(&mut self, op: u16, tx: u32, payload: &[u8]) -> VellumResult<()> {
        let pkt = encode_container(CONTAINER_DATA, op, tx, &[], payload);
        self.write_bulk(&pkt)
    }

    fn read_response(&mut self) -> VellumResult<(u16, Vec<u32>)> {
        let (ctype, code, _tx, payload) = self.read_container()?;
        if ctype != CONTAINER_RESPONSE {
            return Err(VellumError::Plugin(format!(
                "Type de conteneur MTP inattendu: {ctype} (attendu Response)"
            )));
        }
        let mut params = Vec::new();
        for ch in payload.as_chunks::<4>().0 {
            params.push(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
        }
        Ok((code, params))
    }

    fn exec_simple(&mut self, op: u16, params: &[u32]) -> VellumResult<(u16, Vec<u32>)> {
        self.send_command(op, params)?;
        self.read_response()
    }

    fn exec_data_in(&mut self, op: u16, params: &[u32]) -> VellumResult<Vec<u8>> {
        self.send_command(op, params)?;
        let (ctype, code, _tx, payload) = self.read_container()?;
        if ctype == CONTAINER_RESPONSE {
            if code != RESP_OK {
                return Err(VellumError::Plugin(format!(
                    "Erreur MTP op 0x{op:04X}: code 0x{code:04X}"
                )));
            }
            return Ok(Vec::new());
        }
        if ctype != CONTAINER_DATA {
            return Err(VellumError::Plugin(format!(
                "Conteneur MTP inattendu: {ctype}"
            )));
        }
        let (resp_code, _) = self.read_response()?;
        if resp_code != RESP_OK {
            return Err(VellumError::Plugin(format!(
                "Erreur MTP op 0x{op:04X}: code 0x{resp_code:04X}"
            )));
        }
        Ok(payload)
    }

    fn open_session(&mut self) -> VellumResult<()> {
        // Per PTP/MTP spec, OpenSession must use TransactionID = 0
        let pkt = encode_container(CONTAINER_COMMAND, OP_OPEN_SESSION, 0, &[1], &[]);
        self.write_bulk(&pkt)?;
        let (code, _) = self.read_response()?;
        if code == RESP_OK || code == RESP_SESSION_ALREADY_OPEN {
            self.tx_id = 0;
            return Ok(());
        }
        // If device rejected due to a stale session or parameter, try CloseSession then reopen
        let close_pkt = encode_container(CONTAINER_COMMAND, OP_CLOSE_SESSION, 0, &[], &[]);
        let _ = self.write_bulk(&close_pkt);
        let _ = self.read_response();

        let retry_pkt = encode_container(CONTAINER_COMMAND, OP_OPEN_SESSION, 0, &[1], &[]);
        self.write_bulk(&retry_pkt)?;
        let (retry_code, _) = self.read_response()?;
        if retry_code == RESP_OK || retry_code == RESP_SESSION_ALREADY_OPEN {
            self.tx_id = 0;
            Ok(())
        } else {
            Err(VellumError::Plugin(format!(
                "Impossible d'ouvrir la session MTP (code 0x{retry_code:04X})"
            )))
        }
    }

    fn close_session(&mut self) -> VellumResult<()> {
        let _ = self.exec_simple(OP_CLOSE_SESSION, &[]);
        Ok(())
    }

    fn get_storage_ids(&mut self) -> VellumResult<Vec<u32>> {
        let data = self.exec_data_in(OP_GET_STORAGE_IDS, &[])?;
        Ok(parse_u32_array(&data))
    }

    fn get_object_handles(&mut self, parent: u32) -> VellumResult<Vec<u32>> {
        match self.exec_data_in(OP_GET_OBJECT_HANDLES, &[self.storage_id, 0, parent]) {
            Ok(data) => Ok(parse_u32_array(&data)),
            Err(e) if parent == ROOT_PARENT => {
                // Some MTP devices expect 0x00000000 instead of 0xFFFFFFFF for root
                if let Ok(data) = self.exec_data_in(OP_GET_OBJECT_HANDLES, &[self.storage_id, 0, 0])
                {
                    Ok(parse_u32_array(&data))
                } else {
                    Err(e)
                }
            }
            Err(e) => Err(e),
        }
    }

    fn get_object_info(&mut self, handle: u32) -> VellumResult<MtpObjectInfo> {
        let data = self.exec_data_in(OP_GET_OBJECT_INFO, &[handle])?;
        parse_object_info(&data)
    }

    fn get_object_bytes(&mut self, handle: u32) -> VellumResult<Vec<u8>> {
        self.exec_data_in(OP_GET_OBJECT, &[handle])
    }

    fn find_documents_handle(&mut self) -> VellumResult<u32> {
        if let Some(h) = self.docs_handle {
            return Ok(h);
        }
        let root_handles = self.get_object_handles(ROOT_PARENT)?;
        for h in root_handles {
            if let Ok(info) = self.get_object_info(h) {
                if info.format == FMT_ASSOCIATION && info.filename.eq_ignore_ascii_case("documents")
                {
                    self.docs_handle = Some(h);
                    return Ok(h);
                }
            }
        }
        Err(VellumError::NotFound(
            "Dossier 'documents' introuvable sur le Kindle MTP.".to_string(),
        ))
    }

    /// Handle of an existing folder path, without creating anything.
    fn find_folder_path(&mut self, parts: &[&str]) -> VellumResult<Option<u32>> {
        let mut parent = ROOT_PARENT;
        for part in parts {
            let mut found = None;
            for h in self.get_object_handles(parent)? {
                if let Ok(info) = self.get_object_info(h) {
                    if info.format == FMT_ASSOCIATION && info.filename.eq_ignore_ascii_case(part) {
                        found = Some(h);
                        break;
                    }
                }
            }
            match found {
                Some(h) => parent = h,
                None => return Ok(None),
            }
        }
        Ok(Some(parent))
    }

    fn ensure_folder_path(&mut self, parts: &[String]) -> VellumResult<u32> {
        let mut parent = ROOT_PARENT;
        for part in parts {
            let key = (parent, part.to_lowercase());
            if let Some(&cached) = self.folder_cache.get(&key) {
                parent = cached;
                continue;
            }
            let children = self.get_object_handles(parent)?;
            let mut found = None;
            for h in children {
                if let Ok(info) = self.get_object_info(h) {
                    if info.format == FMT_ASSOCIATION {
                        self.folder_cache
                            .insert((parent, info.filename.to_lowercase()), h);
                        if info.filename.eq_ignore_ascii_case(part) {
                            found = Some(h);
                        }
                    }
                }
            }
            if let Some(h) = found {
                parent = h;
                continue;
            }

            // Create missing folder via SendObjectInfo (format = 0x3001)
            let send_parent = if parent == ROOT_PARENT { 0 } else { parent };
            let obj_info =
                build_object_info(self.storage_id, FMT_ASSOCIATION, 0, send_parent, part);
            let tx = self.send_command(OP_SEND_OBJECT_INFO, &[self.storage_id, send_parent])?;
            self.send_data(OP_SEND_OBJECT_INFO, tx, &obj_info)?;
            let (code, params) = self.read_response()?;
            if code != RESP_OK {
                return Err(VellumError::Plugin(format!(
                    "Impossible de créer le dossier MTP '{part}' (code 0x{code:04X})"
                )));
            }
            let new_handle = params.get(2).copied().ok_or_else(|| {
                VellumError::Plugin(format!("Handle manquant après création de '{part}'"))
            })?;
            self.folder_cache.insert(key, new_handle);
            parent = new_handle;
        }
        Ok(parent)
    }

    /// Deletes existing files named `filename` under `parent`: MTP allows duplicate names,
    /// so re-exporting without this would leave several copies on the device.
    fn delete_existing_files(&mut self, parent: u32, filename: &str) -> VellumResult<()> {
        let children = self.get_object_handles(parent)?;
        for h in children {
            let Ok(info) = self.get_object_info(h) else {
                continue;
            };
            if info.format != FMT_ASSOCIATION && info.filename.eq_ignore_ascii_case(filename) {
                let (code, _) = self.exec_simple(OP_DELETE_OBJECT, &[h, 0])?;
                if code != RESP_OK {
                    return Err(VellumError::Plugin(format!(
                        "Impossible de remplacer '{filename}' sur le Kindle MTP (code 0x{code:04X})"
                    )));
                }
                self.file_handle_cache.retain(|_, &mut cached| cached != h);
            }
        }
        Ok(())
    }

    /// Sends `bytes` as `filename` under `parent`, replacing any existing file with that name.
    fn replace_file(&mut self, parent: u32, filename: &str, bytes: &[u8]) -> VellumResult<u32> {
        self.delete_existing_files(parent, filename)?;
        self.send_file(parent, filename, bytes)
    }

    fn send_file(&mut self, parent: u32, filename: &str, bytes: &[u8]) -> VellumResult<u32> {
        let size_u32 = u32::try_from(bytes.len()).map_err(|_| {
            VellumError::Plugin("Fichier trop volumineux (> 4 Go) pour MTP.".to_string())
        })?;
        let send_parent = if parent == ROOT_PARENT { 0 } else { parent };
        let obj_info = build_object_info(
            self.storage_id,
            FMT_UNDEFINED,
            size_u32,
            send_parent,
            filename,
        );
        let tx1 = self.send_command(OP_SEND_OBJECT_INFO, &[self.storage_id, send_parent])?;
        self.send_data(OP_SEND_OBJECT_INFO, tx1, &obj_info)?;
        let (code1, params1) = self.read_response()?;
        if code1 != RESP_OK {
            return Err(VellumError::Plugin(format!(
                "SendObjectInfo refusé pour '{filename}' (code 0x{code1:04X})"
            )));
        }
        let handle = params1.get(2).copied().unwrap_or(0);

        let tx2 = self.send_command(OP_SEND_OBJECT, &[])?;
        self.send_data(OP_SEND_OBJECT, tx2, bytes)?;
        let (code2, _) = self.read_response()?;
        if code2 != RESP_OK {
            return Err(VellumError::Plugin(format!(
                "SendObject refusé pour '{filename}' (code 0x{code2:04X})"
            )));
        }
        Ok(handle)
    }

    fn walk_books(&mut self, folder: u32, rel_prefix: &Path, out: &mut Vec<DeviceBookInfo>) {
        let Ok(handles) = self.get_object_handles(folder) else {
            return;
        };
        for h in handles {
            let Ok(info) = self.get_object_info(h) else {
                continue;
            };
            if info.filename.starts_with('.') {
                continue;
            }
            if info.format == FMT_ASSOCIATION {
                let is_sdr = Path::new(&info.filename)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sdr"));
                if !is_sdr {
                    self.walk_books(h, &rel_prefix.join(&info.filename), out);
                }
                continue;
            }
            if info.filename.eq_ignore_ascii_case("My Clippings.txt")
                || info.filename.to_lowercase().starts_with("my clippings")
            {
                continue;
            }
            let p = Path::new(&info.filename);
            let ext = p
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !matches!(
                ext.as_str(),
                "azw3" | "mobi" | "pdf" | "txt" | "prc" | "kfx"
            ) {
                continue;
            }
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("book")
                .to_string();
            let rel_path = rel_prefix.join(&info.filename);
            self.file_handle_cache.insert(rel_path.clone(), h);
            out.push(DeviceBookInfo {
                title: stem,
                author: "Inconnu".to_string(),
                filename: info.filename.clone(),
                relative_path: rel_path,
                file_size: info.size as u64,
                format: ext,
                progress_percent: None,
                modified_at_epoch: None,
            });
        }
    }
}

/// Runs `f` with the (lazily opened) MTP session on the worker thread.
fn with_session<T: Send + 'static>(
    f: impl FnOnce(&mut MtpSession) -> VellumResult<T> + Send + 'static,
) -> VellumResult<T> {
    run_on_worker(move |session| {
        if session.is_none() {
            *session = Some(MtpSession::open()?);
        }
        let Some(sess) = session.as_mut() else {
            return Err(VellumError::NotFound(
                "Session MTP Kindle indisponible.".to_string(),
            ));
        };
        let res = f(sess);
        if res.is_err() {
            // Drop broken session so next operation can cleanly reconnect
            *session = None;
        }
        res
    })
}

pub fn list_mtp_books() -> VellumResult<Vec<DeviceBookInfo>> {
    with_session(|sess| {
        let docs = sess.find_documents_handle()?;
        let mut books = Vec::new();
        sess.walk_books(docs, Path::new("documents"), &mut books);
        Ok(books)
    })
}

pub fn export_mtp_book(
    book: &Book,
    source_file: &Path,
    bytes: Vec<u8>,
    target_dir_name: &str,
    template_str: &str,
    cover_path: Option<&Path>,
) -> VellumResult<PathBuf> {
    let src_ext = source_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("azw3")
        .to_lowercase();

    let relative_dest = NamingTemplate::format_filename(book, template_str, &src_ext);
    let mut folder_parts = vec![target_dir_name.to_string()];
    if let Some(parent) = relative_dest.parent() {
        for comp in parent.components() {
            if let std::path::Component::Normal(os) = comp {
                let s = os.to_string_lossy().to_string();
                if !s.is_empty() {
                    folder_parts.push(s);
                }
            }
        }
    }

    let target_filename = relative_dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("book.azw3")
        .to_string();
    let cover_bytes = cover_path.and_then(super::kindle::encode_kindle_thumbnail_jpeg);
    let thumb_filename = super::kindle::kindle_thumbnail_filename(&bytes, &book.id);
    let target_dir_name = target_dir_name.to_string();

    with_session(move |sess| {
        let folder_handle = sess.ensure_folder_path(&folder_parts)?;
        let file_handle = sess.replace_file(folder_handle, &target_filename, &bytes)?;
        let rel_path = PathBuf::from(&target_dir_name).join(&relative_dest);
        sess.file_handle_cache.insert(rel_path, file_handle);

        // Recent Kindles do not expose `system/` over MTP (they build thumbnails themselves from
        // the embedded cover of personal documents): only write the thumbnail where it exists.
        if let Some(ref cov) = cover_bytes {
            match sess.find_folder_path(&["system", "thumbnails"]) {
                Ok(Some(thumb_folder)) => {
                    if let Err(e) = sess.replace_file(thumb_folder, &thumb_filename, cov) {
                        tracing::warn!("Miniature Kindle MTP non envoyée : {e}");
                    }
                }
                Ok(None) => tracing::debug!("Kindle MTP sans dossier system/thumbnails"),
                Err(e) => tracing::warn!("Recherche de system/thumbnails impossible : {e}"),
            }
        }

        Ok(PathBuf::from(MTP_SENTINEL)
            .join(&target_dir_name)
            .join(relative_dest))
    })
}

pub fn delete_mtp_book(relative_path: &Path) -> VellumResult<()> {
    let relative_path = relative_path.to_path_buf();
    with_session(move |sess| {
        let handle = sess
            .file_handle_cache
            .get(&relative_path)
            .copied()
            .ok_or_else(|| {
                VellumError::NotFound(format!(
                    "Handle MTP introuvable pour {} (actualisez la liste d'abord)",
                    relative_path.display()
                ))
            })?;
        let (code, _) = sess.exec_simple(OP_DELETE_OBJECT, &[handle, 0])?;
        if code == RESP_OK {
            sess.file_handle_cache.remove(&relative_path);
            Ok(())
        } else {
            Err(VellumError::Plugin(format!(
                "Impossible de supprimer '{}' sur le Kindle MTP (code 0x{code:04X})",
                relative_path.display()
            )))
        }
    })
}

pub fn read_mtp_clippings() -> VellumResult<Option<String>> {
    with_session(|sess| {
        let docs = sess.find_documents_handle()?;
        let handles = sess.get_object_handles(docs)?;
        for h in handles {
            if let Ok(info) = sess.get_object_info(h) {
                if info.filename.eq_ignore_ascii_case("My Clippings.txt") {
                    let bytes = sess.get_object_bytes(h)?;
                    return Ok(Some(String::from_utf8_lossy(&bytes).to_string()));
                }
            }
        }
        Ok(None)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MtpObjectInfo {
    format: u16,
    size: u32,
    filename: String,
}

fn encode_container(ctype: u16, code: u16, tx_id: u32, params: &[u32], payload: &[u8]) -> Vec<u8> {
    let total_len = (12 + params.len() * 4 + payload.len()) as u32;
    let mut out = Vec::with_capacity(total_len as usize);
    out.extend_from_slice(&total_len.to_le_bytes());
    out.extend_from_slice(&ctype.to_le_bytes());
    out.extend_from_slice(&code.to_le_bytes());
    out.extend_from_slice(&tx_id.to_le_bytes());
    for p in params {
        out.extend_from_slice(&p.to_le_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn parse_u32_array(data: &[u8]) -> Vec<u32> {
    if data.len() < 4 {
        return Vec::new();
    }
    let count = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let mut out = Vec::with_capacity(count.min((data.len() - 4) / 4));
    for ch in data[4..].as_chunks::<4>().0.iter().take(count) {
        out.push(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
    }
    out
}

fn parse_ptp_string(slice: &[u8]) -> String {
    if slice.is_empty() {
        return String::new();
    }
    let count = slice[0] as usize;
    if count == 0 || slice.len() < 1 + count * 2 {
        return String::new();
    }
    let mut units = Vec::with_capacity(count);
    for ch in slice[1..=(count * 2)].as_chunks::<2>().0 {
        let u = u16::from_le_bytes([ch[0], ch[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

fn encode_ptp_string(s: &str) -> Vec<u8> {
    let mut units: Vec<u16> = s.encode_utf16().take(254).collect();
    if units.is_empty() {
        return vec![0];
    }
    units.push(0); // NUL terminator
    let mut out = Vec::with_capacity(1 + units.len() * 2);
    out.push(units.len() as u8);
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn parse_object_info(data: &[u8]) -> VellumResult<MtpObjectInfo> {
    if data.len() < 53 {
        return Err(VellumError::Plugin(
            "ObjectInfo MTP trop court.".to_string(),
        ));
    }
    let format = u16::from_le_bytes([data[4], data[5]]);
    let size = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);
    let filename = parse_ptp_string(&data[52..]);
    Ok(MtpObjectInfo {
        format,
        size,
        filename,
    })
}

fn build_object_info(
    storage_id: u32,
    format: u16,
    compressed_size: u32,
    parent_object: u32,
    filename: &str,
) -> Vec<u8> {
    let mut out = vec![0u8; 52];
    out[0..4].copy_from_slice(&storage_id.to_le_bytes());
    out[4..6].copy_from_slice(&format.to_le_bytes());
    out[8..12].copy_from_slice(&compressed_size.to_le_bytes());
    out[38..42].copy_from_slice(&parent_object.to_le_bytes());
    if format == FMT_ASSOCIATION {
        // AssociationType = 1 (GenericFolder)
        out[42..44].copy_from_slice(&1u16.to_le_bytes());
    }
    out.extend_from_slice(&encode_ptp_string(filename));
    out.push(0); // CaptureDate empty
    out.push(0); // ModificationDate empty
    out.push(0); // Keywords empty
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mtp_container_and_object_info_roundtrip() {
        let pkt = encode_container(CONTAINER_COMMAND, OP_OPEN_SESSION, 7, &[1], &[]);
        assert_eq!(pkt.len(), 16);
        assert_eq!(u32::from_le_bytes([pkt[0], pkt[1], pkt[2], pkt[3]]), 16);
        assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), CONTAINER_COMMAND);
        assert_eq!(u16::from_le_bytes([pkt[6], pkt[7]]), OP_OPEN_SESSION);
        assert_eq!(u32::from_le_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]), 7);

        let obj = build_object_info(0x0001_0001, FMT_UNDEFINED, 4096, 10, "Dune.azw3");
        let parsed = parse_object_info(&obj).unwrap();
        assert_eq!(parsed.format, FMT_UNDEFINED);
        assert_eq!(parsed.size, 4096);
        assert_eq!(parsed.filename, "Dune.azw3");
    }

    #[test]
    fn test_parse_u32_array() {
        let mut raw = Vec::new();
        raw.extend_from_slice(&2u32.to_le_bytes());
        raw.extend_from_slice(&100u32.to_le_bytes());
        raw.extend_from_slice(&200u32.to_le_bytes());
        assert_eq!(parse_u32_array(&raw), vec![100, 200]);
    }
}
