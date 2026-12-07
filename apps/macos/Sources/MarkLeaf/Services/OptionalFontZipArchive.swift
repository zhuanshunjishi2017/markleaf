import Compression
import CoreFoundation
import Foundation

/// 字体包 ZIP 的读取器：自己解析中央目录，按偏移取出单个条目。
///
/// 不用 /usr/bin/unzip，是因为 1.7.2 的汇文/朝华包在中文 Windows 上打的，条目名是
/// GBK 编码且没有 UTF-8 标志（EFS）。unzip 在没有 LANG 的图形界面进程里把这类名字
/// 列成一串问号，在 UTF-8 终端里原样吐 GBK 字节，两种情况都对不上清单。这里按字节
/// 读名字：有标志、或本身是合法 UTF-8 的按 UTF-8，否则按 GB18030（GBK 的超集）。
///
/// 只支持字体包用得到的那一部分 ZIP：单卷、非 Zip64、未加密、存储或 Deflate。整个
/// 归档的 SHA-256 在解析之前已经核对过（见 OptionalFontInstallerCore），所以这里只防
/// 越界和截断。
struct OptionalFontZipArchive {
    struct Entry {
        /// 解码后的条目路径；目录条目以「/」结尾。
        let name: String
        /// 解压后的字节数。
        let size: Int
        let compressedSize: Int
        let crc: UInt32
        let method: UInt16
        let dataOffset: Int
    }

    private static let localFileHeaderSignature = 0x0403_4B50 // PK\x03\x04
    private static let centralDirectorySignature = 0x0201_4B50 // PK\x01\x02
    private static let endOfCentralDirectorySignature = 0x0605_4B50 // PK\x05\x06
    private static let localFileHeaderBytes = 30
    private static let centralDirectoryHeaderBytes = 46
    private static let endOfCentralDirectoryBytes = 22
    private static let unsignedMax16 = 0xFFFF
    private static let unsignedMax32 = 0xFFFF_FFFF
    /// 通用位标志：bit 0 加密，bit 11 名字是 UTF-8（EFS）。
    private static let flagEncrypted = 0x0001
    private static let flagUTF8 = 0x0800
    private static let methodStored: UInt16 = 0
    private static let methodDeflated: UInt16 = 8

    private static let gb18030 = String.Encoding(
        rawValue: CFStringConvertEncodingToNSStringEncoding(
            CFStringEncoding(CFStringEncodings.GB_18030_2000.rawValue)))

    private let data: Data

    /// 中央目录里的全部条目（含目录条目），按归档内的顺序。
    let entries: [Entry]

    /// 不带状态的适配器，供 OptionalFontInstallerCore 逐次调用；自己不持有归档。
    init() {
        data = Data()
        entries = []
    }

    init(contentsOf archiveURL: URL) throws {
        data = try Data(contentsOf: archiveURL, options: .mappedIfSafe)
        entries = try data.withUnsafeBytes { try Self.readCentralDirectory($0) }
    }

    func entry(named path: String) -> Entry? {
        entries.first { $0.name == path }
    }

    /// 取出条目的内容。压缩数据必须正好是 compressedSize 个字节，解出来正好 size 个
    /// 字节、CRC-32 相符，任何一处不对都抛错。
    func extract(_ entry: Entry) throws -> Data {
        try data.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) -> Data in
            guard !entry.name.hasSuffix("/") else {
                throw Self.malformed("cannot extract a directory entry: \(entry.name)")
            }
            guard entry.dataOffset + entry.compressedSize <= bytes.count else {
                throw Self.malformed("entry data lies outside the archive")
            }
            let compressed = (bytes.baseAddress! + entry.dataOffset).assumingMemoryBound(to: UInt8.self)
            let content: Data
            switch entry.method {
            case Self.methodStored:
                content = Data(bytes: compressed, count: entry.compressedSize)
            case Self.methodDeflated:
                guard entry.size > 0 else { return Data() }
                let output = UnsafeMutablePointer<UInt8>.allocate(capacity: entry.size)
                defer { output.deallocate() }
                let written = compression_decode_buffer(
                    output, entry.size, compressed, entry.compressedSize, nil, COMPRESSION_ZLIB)
                guard written == entry.size else {
                    throw Self.malformed("deflate data in \(entry.name) is corrupt or truncated")
                }
                content = Data(bytes: output, count: written)
            default:
                throw Self.malformed("unsupported compression method \(entry.method) in \(entry.name)")
            }
            guard content.count == entry.size, Self.crc32(content) == entry.crc else {
                throw Self.malformed("\(entry.name): size or CRC-32 does not match the directory")
            }
            return content
        }
    }

    // MARK: - 中央目录

    private static func readCentralDirectory(_ bytes: UnsafeRawBufferPointer) throws -> [Entry] {
        let endRecord = try findEndOfCentralDirectory(bytes)
        guard try u16(bytes, endRecord + 4) == 0, try u16(bytes, endRecord + 6) == 0 else {
            throw malformed("multi-volume archives are not supported")
        }
        let count = try u16(bytes, endRecord + 10)
        let directorySize = try u32(bytes, endRecord + 12)
        let directoryOffset = try u32(bytes, endRecord + 16)
        guard count != unsignedMax16, directorySize != unsignedMax32, directoryOffset != unsignedMax32 else {
            throw malformed("Zip64 archives are not supported")
        }
        guard directoryOffset + directorySize <= endRecord else {
            throw malformed("central directory lies outside the archive")
        }
        let directoryEnd = directoryOffset + directorySize

        var entries: [Entry] = []
        entries.reserveCapacity(count)
        var position = directoryOffset
        for _ in 0..<count {
            guard position + centralDirectoryHeaderBytes <= directoryEnd else {
                throw malformed("central directory is truncated")
            }
            guard try u32(bytes, position) == centralDirectorySignature else {
                throw malformed("bad central directory entry")
            }
            let flags = try u16(bytes, position + 8)
            let method = try u16(bytes, position + 10)
            let crc = UInt32(try u32(bytes, position + 16))
            let compressedSize = try u32(bytes, position + 20)
            let size = try u32(bytes, position + 24)
            let nameLength = try u16(bytes, position + 28)
            let extraLength = try u16(bytes, position + 30)
            let commentLength = try u16(bytes, position + 32)
            let localHeaderOffset = try u32(bytes, position + 42)
            let recordEnd = position + centralDirectoryHeaderBytes + nameLength + extraLength + commentLength
            guard recordEnd <= directoryEnd else { throw malformed("central directory is truncated") }
            guard flags & flagEncrypted == 0 else { throw malformed("encrypted entries are not supported") }
            guard compressedSize != unsignedMax32, size != unsignedMax32, localHeaderOffset != unsignedMax32 else {
                throw malformed("Zip64 archives are not supported")
            }
            let nameStart = position + centralDirectoryHeaderBytes
            let name = try decodeEntryName(
                Array(bytes[nameStart..<(nameStart + nameLength)]), flagged: flags & flagUTF8 != 0)
            guard !name.isEmpty else { throw malformed("empty entry name") }
            // 数据紧跟在条目自己的局部头后面；局部头里的名字长度、扩展字段长度可以和
            // 中央目录里的不同（汇文/朝华包两处的扩展字段就不一样长），必须单独读
            guard try u32(bytes, localHeaderOffset) == localFileHeaderSignature else {
                throw malformed("bad local file header")
            }
            let dataOffset = localHeaderOffset + localFileHeaderBytes
                + (try u16(bytes, localHeaderOffset + 26)) + (try u16(bytes, localHeaderOffset + 28))
            guard dataOffset + compressedSize <= bytes.count else {
                throw malformed("entry data lies outside the archive")
            }
            entries.append(Entry(
                name: name, size: size, compressedSize: compressedSize, crc: crc,
                method: UInt16(method), dataOffset: dataOffset))
            position = recordEnd
        }
        guard position == directoryEnd else {
            throw malformed("central directory size does not match its entries")
        }
        return entries
    }

    /// 尾部记录（PK\x05\x06）后面可以跟一段注释，注释里也可能出现同样的签名。
    /// 所以从后往前找，取「后面正好剩下注释长度所指字节数」的那一个。
    private static func findEndOfCentralDirectory(_ bytes: UnsafeRawBufferPointer) throws -> Int {
        let tailStart = max(0, bytes.count - 0xFFFF - endOfCentralDirectoryBytes)
        var index = bytes.count - endOfCentralDirectoryBytes
        while index >= tailStart {
            if try u32(bytes, index) == endOfCentralDirectorySignature,
               try u16(bytes, index + 20) == bytes.count - index - endOfCentralDirectoryBytes {
                return index
            }
            index -= 1
        }
        throw malformed("no end of central directory record")
    }

    private static func decodeEntryName(_ raw: [UInt8], flagged: Bool) throws -> String {
        if let utf8 = String(bytes: raw, encoding: .utf8) { return utf8 }
        guard !flagged else { throw malformed("entry name flagged UTF-8 is not valid UTF-8") }
        guard let name = String(bytes: raw, encoding: gb18030) else {
            throw malformed("entry name is neither UTF-8 nor GB18030")
        }
        return name
    }

    private static func u16(_ bytes: UnsafeRawBufferPointer, _ offset: Int) throws -> Int {
        guard offset >= 0, offset + 2 <= bytes.count else { throw malformed("record is truncated") }
        return Int(bytes[offset]) | Int(bytes[offset + 1]) << 8
    }

    private static func u32(_ bytes: UnsafeRawBufferPointer, _ offset: Int) throws -> Int {
        guard offset >= 0, offset + 4 <= bytes.count else { throw malformed("record is truncated") }
        return Int(bytes[offset]) | Int(bytes[offset + 1]) << 8
            | Int(bytes[offset + 2]) << 16 | Int(bytes[offset + 3]) << 24
    }

    private static func malformed(_ message: String) -> OptionalFontArchiveError {
        .malformed(message)
    }

    // MARK: - CRC-32（ZIP 用的 IEEE 802.3，反射多项式）

    private static let crcTable: [UInt32] = (0..<256).map { index -> UInt32 in
        var value = UInt32(index)
        for _ in 0..<8 {
            value = value & 1 == 1 ? 0xEDB8_8320 ^ (value >> 1) : value >> 1
        }
        return value
    }

    static func crc32(_ data: Data) -> UInt32 {
        var crc: UInt32 = 0xFFFF_FFFF
        data.withUnsafeBytes { (bytes: UnsafeRawBufferPointer) in
            for byte in bytes {
                crc = crcTable[Int((crc ^ UInt32(byte)) & 0xFF)] ^ (crc >> 8)
            }
        }
        return crc ^ 0xFFFF_FFFF
    }
}

extension OptionalFontZipArchive: OptionalFontArchiveProviding {
    func listEntries(in archiveURL: URL) throws -> [String] {
        try Self(contentsOf: archiveURL).entries.map(\.name)
    }

    func extract(entry: String, from archiveURL: URL, to destinationURL: URL) throws {
        let archive = try Self(contentsOf: archiveURL)
        guard let found = archive.entry(named: entry) else {
            throw OptionalFontArchiveError.entryNotFound(entry)
        }
        let content = try archive.extract(found)
        try FileManager.default.createDirectory(
            at: destinationURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try content.write(to: destinationURL, options: .atomic)
    }
}
