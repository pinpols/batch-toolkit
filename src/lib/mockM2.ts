/**
 * M2 浏览器模拟 IPC 统一入口：按职责拆分为通用存储、结构预检与浏览验签三个子模块。
 */
export {
  mockPickLocalDirectory,
  mockPickSavePath,
  mockReadTextFile,
  mockWriteTextFile,
} from '@/lib/mockM2Common'
export {
  mockInferSchema,
  mockInspectDirectory,
  mockInspectGzip,
  mockInspectJsonl,
  mockProfileFile,
  mockValidateRules,
  mockValidateSchema,
} from '@/lib/mockM2Inspect'
export {
  mockGenerateChk,
  mockPreviewLines,
  mockPreviewTail,
  mockSearchFile,
  mockVerifyChk,
  mockVerifyDirectoryChk,
} from '@/lib/mockM2SidecarExplore'
